// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    /* ---------------- WHAT THE DAILY SUMMARY COUNTED ---------------- */
    // The daily message opens this list, so it holds exactly the problems of that message, with their state of now.
    let aqRemain = null;
    let aqRemainFailed = null;

    async function readRemaining() {
      let got = null;
      let failed = null;
      try {
        got = await window.FdaiParts.fetchJson("/api/v1/operations/remaining-problems");
        if (got?.measurement_status !== "measured") failed = new Error(got?.reason || "not measured");
      } catch (err) {
        failed = err;
      }
      aqRemainFailed = failed;
      if (!failed) aqRemain = got;
      if (aqListView === "remaining") renderOpsAlerts();
    }

    /** A finding of the subscription checks has no alert record, so its words come with it. */
    function aqRemainRow(al) {
      const row = aqReadAlertRow(al);
      const f = al.finding;
      if (!f) return row;
      const at = f.last_seen || al.detected_at;
      return {
        ...row, at, atMs: Date.parse(at) || 0, title: opsPair(f.title), target: opsPair(f.place), kindName: opsTx("구독 보안 점검", "Subscription security check"),
        reading: { ...row.reading, summary: f.what, next: f.next[0] ? f.next : ["대상 리소스의 상태와 최근 변경을 확인하세요.", "Check the state and the latest changes of the resource."] },
      };
    }

    /** The rows of the list and the text beside the title, or what to show instead of a list. */
    function aqRemainRows() {
      if (aqRemainFailed) return { blank: window.FdaiParts.failure(aqRemainFailed, readRemaining) };
      if (!aqRemain) return { blank: window.FdaiParts.loading(8, opsTx("남은 문제를 읽는 중", "Reading the problems that are left")) };
      if (!aqRemain.at) {
        return { blank: window.FdaiParts.state("empty", {
          title: opsTx("아직 하루 요약이 없습니다", "No daily summary yet"),
          text: opsTx("하루 한 번, 이미 알렸지만 남아 있는 긴급·높음 문제를 모아 여기에 보여 줍니다. 시각은 외부 연동에서 정합니다.", "Once a day, the critical and high problems that you were told about and that are still there are listed here. The hour is set in Integrations."),
        }) };
      }
      const rows = aqList(aqRemain.items).map(aqRemainRow).sort((a, b) => Number(a.state === "resolved") - Number(b.state === "resolved"));
      const when = formatEventClockWithDate(aqRemain.at * 1000);
      const total = rows.length + Number(aqRemain.gone || 0);
      const left = rows.filter((a) => a.state !== "resolved").length;
      const said = total === left
        ? opsTx(`${when} 요약에 센 ${total.toLocaleString()}건`, `${total.toLocaleString()} counted in the summary of ${when}`)
        : opsTx(`${when} 요약에 센 ${total.toLocaleString()}건 중 ${left.toLocaleString()}건 남음`, `${left.toLocaleString()} left of ${total.toLocaleString()} counted in the summary of ${when}`);
      return rows.length ? { rows, said } : { said, blank: window.FdaiParts.state("empty", { title: opsTx("남은 문제가 없습니다", "No problem is left") }) };
    }

    function openShieldFinding(a, trigger) {
      const { al } = a;
      const f = al.finding;
      const isOver = a.state === "resolved";
      // An account has no address of its own, so its subscription stands in a line below.
      const hasPlace = String(al.resource || "").split("/").length > 3;
      const isAccount = !hasPlace && f.place[0] !== "구독 전체";
      const target = hasPlace ? { name: a.target, ref: al.resource, icon: iconForResourceType(al.resource) }
        : !isAccount ? { name: a.target, ref: al.resource }
          : { name: a.target, ...(f.is_identity ? { type: "microsoft.managedidentity/userassignedidentities", sub: opsTx("관리 ID", "Managed identity") } : {}) };
      return window.FdaiParts.drawer.open({
        title: a.title,
        badge: aqSeverity(a.severity),
        meta: isOver ? opsTx("해결됨", "Resolved") : opsTx("남아 있음", "Still there"),
        summary: [
          f.what[0] ? opsPair(f.what) : opsTx(`${a.target}에서 찾은 문제입니다.`, `Found on ${a.target}.`),
          isOver ? opsTx("요약을 보낸 뒤의 점검에서는 더 이상 나오지 않았습니다.", "The checks after the summary no longer found it.") : "",
        ].filter(Boolean),
        targets: [target],
        where: isAccount ? [al.resource] : undefined,
        next: isOver ? null : { text: opsPair(a.reading.next) },
        facts: [
          [opsTx("상태", "State"), !f.state_read ? opsTx("지금 상태를 읽지 못함", "The state of now could not be read") : isOver ? opsTx("해결됨", "Resolved") : opsTx("남아 있음", "Still there")],
          [opsTx("처음 알린 시각", "First told"), al.detected_at ? formatEventClockWithDate(al.detected_at) : ""],
          isOver ? null : [opsTx("마지막으로 확인한 시각", "Last found"), f.last_seen ? formatEventClockWithDate(f.last_seen) : ""],
          [opsTx("감지한 곳", "Detected by"), a.kindName],
        ].filter(Boolean),
        refs: [[opsTx("점검 결과 ID", "Finding ID"), a.id]],
        context: { source_domain: "operations", source_panel: "alert-quality", entity_kind: "azure_resource", observed_at: a.at, raw_reason: "shield_finding" },
        ask: opsTx(`${a.target}의 '${a.title}' 문제를 어떻게 고치면 돼?`, `How do I fix "${a.title}" on ${a.target}?`),
      }, trigger);
    }
