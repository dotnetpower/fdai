// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

  // Addresses outside that this installation cannot reach (GET /api/v1/settings/outbound-paths).
  // One notice in the bell stands for all of them. It appears when the server counts a path as blocked,
  // which takes minutes of failures in a row, and goes away by itself. See network-connectivity-matrix.md.
  function initOutboundPaths() {
    const URL_PATHS = "/api/v1/settings/outbound-paths";
    const NOTICE = "outbound-paths";
    const SCREEN = "/settings/diagnostics?view=outbound";
    const EVERY_MS = 60000;
    const listeners = new Set();
    let last = null;
    let failure = null;

    const parts = () => window.FdaiParts;
    const t = (ko, en) => parts().tx(ko, en);
    const words = (pair) => (pair ? t(pair.ko, pair.en) : "");
    const address = (p) => `${p.host}:${p.port}`;
    // What the firewall has to allow. It covers more than the tested host where Azure changes hosts.
    const toAllow = (p) => p.firewall_name || p.host;

    // The clock of the reader, the same way as on the settings screens.
    function when(seconds, long) {
      if (!seconds) return "";
      const zone = document.documentElement.getAttribute("data-display-tz") || undefined;
      const en = document.documentElement.lang.toLowerCase().startsWith("en");
      const shape = { month: en ? "short" : "long", day: "numeric", hour: "2-digit", minute: "2-digit", hourCycle: "h23", ...(long ? { second: "2-digit" } : {}) };
      const write = (timeZone) => new Intl.DateTimeFormat(en ? "en-US" : "ko-KR", { ...shape, timeZone }).format(new Date(seconds * 1000));
      try { return write(zone); } catch (_e) { return write(undefined); }
    }

    // What the test saw, and what the owner of the firewall has to change.
    function causeWords(p) {
      const inside = p.private_address
        ? t("이 이름은 사설 IP로 연결됩니다. 프라이빗 엔드포인트 앞의 네트워크 보안 그룹과 경로를 확인하세요.", "This name leads to a private IP. Check the network security group and the route in front of the private endpoint.")
        : "";
      const allow = inside || t(`FDAI가 설치된 서브넷에서 ${toAllow(p)}로 나가는 TCP ${p.port} 연결을 허용하세요.`, `Allow outbound TCP ${p.port} from the subnet of FDAI to ${toAllow(p)}.`);
      return {
        name_not_found: {
          seen: t("주소 이름을 IP로 바꾸지 못했습니다 (DNS)", "The name has no IP address (DNS)"),
          fix: t(`FDAI가 쓰는 DNS 서버가 ${p.host}를 찾을 수 있게 하세요. DNS 서버로 가는 53번 포트가 막혀 있는지도 확인하세요.`, `Make sure that the DNS server of FDAI can resolve ${p.host}, and that port 53 to the DNS server is open.`),
        },
        no_answer: { seen: t("연결을 시도해도 응답이 없습니다. 방화벽이 통신을 버릴 때 이렇게 보입니다", "Nothing answers the connection. It looks like this when a firewall drops traffic"), fix: allow },
        refused: { seen: t("연결을 바로 거절했습니다", "The connection was refused at once"), fix: allow },
        cut_off: {
          seen: t("연결되자마자 끊깁니다. 방화벽이 주소 이름을 보고 막을 때 이렇게 보입니다", "The connection ends at once. It looks like this when a firewall blocks by host name"),
          fix: inside || t(`방화벽의 애플리케이션 규칙에서 ${toAllow(p)} (HTTPS ${p.port})를 허용하세요.`, `Allow ${toAllow(p)} (HTTPS ${p.port}) in the application rules of the firewall.`),
        },
        foreign_certificate: {
          seen: t("중간 장비가 다른 인증서로 답합니다", "Something in between answers with another certificate"),
          fix: t(`방화벽의 TLS 검사 대상에서 ${toAllow(p)}를 빼세요.`, `Leave ${toAllow(p)} out of the TLS inspection of the firewall.`),
        },
      }[p.cause] || { seen: "", fix: allow };
    }

    const noName = (p) => p.cause === "name_not_found";

    function badgeOf(p) {
      if (p.state === "blocked" && noName(p)) return { text: t("DNS 실패", "DNS failure"), tone: "sec" };
      return {
        blocked: { text: t("막힘", "Blocked"), tone: "sec" },
        checking: { text: t("확인 중", "Checking"), tone: "sre" },
        remote_problem: { text: t("상대 서비스 오류", "Their problem"), tone: "sre" },
        open: { text: t("연결됨", "Reachable"), tone: "live" },
      }[p.state] || { text: t("확인 안 됨", "Not checked"), tone: "neutral" };
    }

    const requestText = (items) => [
      t("FDAI 외부 연결 요청", "Outbound connection request for FDAI"),
      t("방향: 나가는 연결 (출발지: FDAI가 설치된 서브넷)", "Direction: outbound (source: the subnet of FDAI)"),
      ...items.map((p) => `- ${toAllow(p)}  TCP ${p.port}  (${words(p.name)})\n  ${causeWords(p).fix}`),
    ].join("\n");

    async function copy(text) {
      try {
        await navigator.clipboard.writeText(text);
        showToast(t("복사했습니다.", "Copied."));
      } catch (_e) {
        showToast(t("복사하지 못했습니다. 글을 직접 선택해 복사하세요.", "Could not copy. Select the text and copy it."));
      }
    }

    function requestSection(items) {
      const pre = document.createElement("pre");
      pre.className = "fp-copy-text";
      pre.textContent = requestText(items);
      const box = document.createElement("div");
      box.append(pre, parts().button({ label: t("요청 내용 복사", "Copy the request"), kind: "main", onClick: () => copy(requestText(items)) }));
      return { title: items.every(noName) ? t("DNS 담당자에게 보낼 내용", "For the owner of the DNS server") : t("방화벽 담당자에게 보낼 내용", "For the owner of the firewall"), node: box };
    }

    const screenLink = () => ({ label: t("외부 연결 전체 보기", "All outside connections"), href: SCREEN });

    function openPath(p, trigger) {
      const cause = causeWords(p);
      const bad = p.state === "blocked" || p.state === "checking";
      const summary = {
        blocked: words(p.effect),
        checking: t("방금 연결에 실패해 다시 확인하고 있습니다. 몇 분 동안 계속 실패하면 알림으로 알립니다.", "It just failed and is being checked again. You get a notice when it keeps failing for some minutes."),
        remote_problem: t("길은 열려 있지만 상대 서비스가 오류로 답합니다. 방화벽 문제가 아닙니다.", "The path is open, but the other side answers with an error. The firewall is not the cause."),
        open: t("정상으로 연결됩니다.", "It can be reached."),
      }[p.state] || t("최근에 확인한 결과가 없습니다.", "There is no recent result.");
      return parts().drawer.open({
        id: `path:${p.id}`,
        title: words(p.name),
        badge: badgeOf(p),
        summary,
        facts: [
          [t("주소", "Address"), address(p)],
          bad && [t("언제부터", "Since"), when(p.failing_since)],
          bad && [t("확인된 모습", "What was seen"), cause.seen],
          p.state === "remote_problem" && [t("상대의 답", "Their answer"), p.remote_problem === "no_http_answer" ? t("답이 오지 않음", "No answer") : p.remote_problem],
          p.state !== "blocked" && [t("막히면 생기는 일", "When it is blocked"), words(p.effect)],
          [t("마지막으로 연결된 때", "Last reached"), when(p.last_reached_at), t("확인을 시작한 뒤로 연결된 적이 없습니다", "Not reached since the checks began")],
          [t("마지막 확인", "Last checked"), when(p.checked_at)],
        ].filter(Boolean),
        sections: bad ? [requestSection([p])] : [],
        next: p.state === "blocked"
          ? { text: t("길이 열리면 몇 분 안에 알림이 저절로 사라집니다.", "The notice goes away within minutes after the path is open."), steps: [cause.fix], links: [screenLink()] }
          : { text: t("할 일은 없습니다.", "Nothing needs to be done."), links: [screenLink()] },
        context: { entity_kind: "outbound_path", raw_reason: [badgeOf(p).text, address(p), bad ? cause.seen : ""].filter(Boolean).join(" · ") },
      }, trigger);
    }

    function openBlocked(trigger) {
      const items = blocked();
      if (items.length === 1) return openPath(items[0], trigger);
      const first = Math.min(...items.map((p) => p.failing_since || Infinity));
      return parts().drawer.open({
        id: "path:blocked",
        title: noticeTitle(items),
        badge: { text: t("연결 안 됨", "Not reachable"), tone: "sec" },
        summary: t("아래 기능이 외부 주소에 연결하지 못해 제대로 동작하지 않습니다.", "These functions do not work, because they cannot reach their addresses."),
        targets: items.map((p) => ({ name: words(p.name), sub: `${address(p)} · ${words(p.effect)}` })),
        facts: [[t("언제부터", "Since"), Number.isFinite(first) ? when(first) : ""], [t("확인된 모습", "What was seen"), [...new Set(items.map((p) => causeWords(p).seen))].join(". ")]],
        sections: [requestSection(items)],
        next: { text: t("길이 열리면 몇 분 안에 알림이 저절로 사라집니다.", "The notice goes away within minutes after the paths are open."), links: [screenLink()] },
      }, trigger);
    }

    const blocked = () => (last ? last.items.filter((p) => p.state === "blocked") : []);
    const noticeTitle = (items) => (items.length === 1
      ? (noName(items[0])
        ? t(`${words(items[0].name)}: 주소를 찾지 못합니다 (DNS)`, `${words(items[0].name)}: the address is not found (DNS)`)
        : t(`${words(items[0].name)}: 외부 연결이 막혔습니다`, `${words(items[0].name)}: the connection is blocked`))
      : t(`외부 주소 ${items.length}곳에 연결하지 못합니다`, `${items.length} outside addresses cannot be reached`));

    // The chat page has no detail drawer, so the notice leads to the list there.
    const openReview = () => {
      if (openBlocked(document.getElementById("fdaiNotifTrigger"))) return true;
      location.href = SCREEN;
      return true;
    };

    function notify() {
      const items = blocked();
      if (!items.length) return window.fdaiNotifications?.removeReview(NOTICE);
      const since = Math.min(...items.map((p) => p.failing_since || Infinity));
      return window.fdaiNotifications?.push({
        reviewKey: NOTICE,
        // A notice that was read stays read on the next page, until another path is blocked.
        stateKey: items.map((p) => `${p.id}@${p.failing_since}`).sort().join(","),
        title: noticeTitle(items),
        body: [items.length === 1 ? address(items[0]) : items.map((p) => words(p.name)).join(", "), Number.isFinite(since) ? t(`${when(since)}부터`, `since ${when(since)}`) : ""].filter(Boolean).join(" · "),
        tone: "sec",
        openReview,
      });
    }

    async function refresh() {
      try {
        // With a signal the shell does not answer from its short store, so a reload is a real one.
        last = await parts().fetchJson(URL_PATHS, { signal: new AbortController().signal });
        failure = null;
        notify();
      } catch (err) {
        failure = err; // the notice stays as it was: a failed reading is not a recovery
      }
      listeners.forEach((fn) => fn());
    }

    window.fdaiOutboundPaths = {
      state: () => ({ data: last, failure }),
      refresh, openPath, badgeOf, address, toAllow, when, words, causeWords, requestText, copy,
      open: (id, trigger) => {
        if (id === "path:blocked") return blocked().length > 0 && openBlocked(trigger);
        const p = last && last.items.find((x) => `path:${x.id}` === id);
        return Boolean(p) && openPath(p, trigger);
      },
      onChange: (fn) => listeners.add(fn),
    };

    window.setTimeout(() => {
      refresh();
      window.setInterval(() => { if (document.visibilityState !== "hidden") refresh(); }, EVERY_MS);
      document.addEventListener("visibilitychange", () => { if (document.visibilityState !== "hidden") refresh(); });
      ["fdai:locale-change", "fdai:timezone-change"].forEach((name) => window.addEventListener(name, () => { if (last) notify(); }));
    }, 0);
  }
