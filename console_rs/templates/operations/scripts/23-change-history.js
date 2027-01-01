// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    /* ---------------- CHANGE HISTORY: WHAT IS KNOWN ABOUT THE PAST, AND FILLING WHAT IS MISSING ---------------- */
    const HIST_PANEL = "change-history";
    const HIST_API = "/api/v1/operations/change-history";
    // <fdai-ops-history-logic>
    const HIST_DAY = 86400000;
    const HIST_DAYS = 90;
    const HIST_PERIODS = [[7, ["지난 1주", "Last week"]], [30, ["지난 1개월", "Last month"]], [90, ["지난 3개월", "Last 3 months"]]];
    /** One page of the Activity Log holds about this many events. A quiet day is one part, and a busy one has four. */
    const HIST_PAGE_EVENTS = 150;
    const HIST_QUIET_EVENTS = 3000;
    const HIST_ROW_KB = 2.2;
    /** So many subscriptions are read at the same time, and so many parts of each. */
    const HIST_AT_ONCE = 4;
    const HIST_PARTS_AT_ONCE = 2;
    /** Azure limits how often one subscription can be read, so there is a second between two requests. */
    const HIST_SECONDS_A_READ = 1;
    const HIST_LONG_SECONDS = 3600;
    /** A longer period than this is a choice, and no suggestion. */
    const HIST_LARGE_MB = 2048;

    const HIST_KIND_TEXT = {
      live: ["실시간으로 기록", "Recorded live"], late: ["나중에 자동으로 읽음", "Read later by itself"],
      filled: ["Azure 기록으로 채움", "Filled from Azure"], none: ["기록 없음", "No record"],
    };
    const histIsRunning = (run) => ["asked", "running", "stopping"].includes(run?.state);
    const histCanRead = (sub) => sub.check?.state === "ok" || (!sub.check && Boolean(sub.id));

    /** Share of each kind for each of the last 90 days, over all subscriptions. */
    function histDays(subs, now) {
      return Array.from({ length: HIST_DAYS }, (_, i) => {
        const from = now - (HIST_DAYS - i) * HIST_DAY;
        const day = { from, to: from + HIST_DAY, live: 0, late: 0, filled: 0 };
        subs.forEach((sub) => (sub.known || []).forEach(([start, end, kind]) => {
          const part = Math.min(end, day.to) - Math.max(start, day.from);
          if (part > 0 && kind in day) day[kind] += part / HIST_DAY / subs.length;
        }));
        day.none = Math.max(0, 1 - day.live - day.late - day.filled);
        if (day.none < 0.01) day.none = 0;
        return day;
      });
    }

    /** How much there is to fill in a period, and how long it takes. */
    function histEstimate(subs, days) {
      const sum = { days, missingMs: 0, blockedMs: 0, seconds: 0, rows: 0, mb: 0, subs: 0, blocked: 0, unknown: 0 };
      let longest = 0;
      subs.forEach((sub) => {
        const missing = Number(sub.missing_ms?.[days]) || 0;
        if (!missing) return;
        if (!histCanRead(sub)) {
          sum.blocked += 1;
          sum.blockedMs += missing;
          return;
        }
        sum.subs += 1;
        sum.missingMs += missing;
        if (!sub.check) { sum.unknown += 1; return; }
        let [reads, newer] = [0, 0];
        // Old days often have a different number of changes than new ones, so each age counts for itself.
        (sub.check.ages?.length ? sub.check.ages : [{ ...sub.check, days }]).filter((age) => age.days <= days).forEach((age) => {
          const upTo = Number(sub.missing_ms[age.days]) || 0;
          const dayCount = Math.max(0, upTo - newer) / HIST_DAY;
          newer = upTo;
          const partsADay = age.events_a_day < HIST_QUIET_EVENTS ? 1 : 4;
          reads += dayCount * Math.max(partsADay, age.events_a_day / HIST_PAGE_EVENTS + partsADay / 2);
          sum.rows += dayCount * age.rows_a_day;
        });
        const seconds = reads * Math.max(HIST_SECONDS_A_READ, sub.check.ms_per_request / 1000 / HIST_PARTS_AT_ONCE);
        longest = Math.max(longest, seconds);
        sum.seconds += seconds;
      });
      sum.seconds = Math.max(longest, sum.seconds / HIST_AT_ONCE);
      sum.mb = sum.rows * HIST_ROW_KB / 1024;
      return sum;
    }

    /** How long a run still takes. What the filled part needed corrects an estimate that is too low. */
    function histTimeLeft(subs, days) {
      let [longest, sum] = [0, 0];
      subs.filter((s) => s.progress?.state === "running" || s.progress?.state === "waiting").forEach((sub) => {
        const { filled_ms: filled = 0, total_ms: total = 0, requests = 0 } = sub.progress;
        const measured = filled >= total * 0.05 && filled ? requests * HIST_SECONDS_A_READ * Math.max(0, total - filled) / filled : 0;
        const seconds = Math.max(histEstimate([sub], days).seconds, measured);
        longest = Math.max(longest, seconds);
        sum += seconds;
      });
      return Math.max(longest, sum / HIST_AT_ONCE);
    }

    /** The longest period that ends within an hour, stays small and adds something. 0 when nothing is missing. */
    function histSuggest(subs) {
      const all = HIST_PERIODS.map(([days]) => histEstimate(subs, days)).filter((e) => e.missingMs > 0);
      if (!all.length) return 0;
      const fits = all.filter((e) => e.seconds <= HIST_LONG_SECONDS && e.mb <= HIST_LARGE_MB);
      const best = fits.length ? fits[fits.length - 1] : all[0];
      // A longer period with the same missing time adds nothing.
      return all.find((e) => e.missingMs >= best.missingMs * 0.99).days;
    }

    function histSpanText(ms) {
      if (ms >= HIST_DAY * 0.95) { const n = Math.round(ms / HIST_DAY); return [`${n}일`, n === 1 ? "1 day" : `${n} days`]; }
      if (ms >= 3600000) { const n = Math.round(ms / 3600000); return [`${n}시간`, n === 1 ? "1 hour" : `${n} hours`]; }
      const n = Math.max(1, Math.round(ms / 60000));
      return [`${n}분`, `${n} min`];
    }
    const histTimeText = (seconds) => (seconds < 60 ? ["1분 이내", "less than a minute"] : seconds < 3600 ? [`약 ${Math.ceil(seconds / 60)}분`, `about ${Math.ceil(seconds / 60)} min`] : [`약 ${Math.ceil(seconds / 3600)}시간`, `about ${Math.ceil(seconds / 3600)} h`]);
    const histSizeText = (mb) => (mb < 1 ? ["1MB 미만", "less than 1 MB"]
      : mb >= 1024 ? [`약 ${(mb / 1024).toFixed(1)}GB`, `about ${(mb / 1024).toFixed(1)} GB`]
      : [`약 ${Math.ceil(mb)}MB`, `about ${Math.ceil(mb)} MB`]);

    /** What the chosen period adds to the database, beside the size it has now. */
    function histGrowthText(mb, databaseMb) {
      const [ko, en] = histSizeText(mb);
      const now = databaseMb > 0 ? histSizeText(databaseMb) : null;
      return [
        `데이터베이스는 ${ko} 늘어납니다${now ? ` (지금 ${now[0]})` : ""}.${mb > HIST_LARGE_MB ? " 많이 늘어나므로 남은 저장 공간을 먼저 확인하거나 더 짧은 기간을 고르세요." : ""}`,
        `The database grows by ${en}${now ? ` (now ${now[1]})` : ""}.${mb > HIST_LARGE_MB ? " This is a lot, so check the free storage first or choose a shorter period." : ""}`,
      ];
    }

    /** Why a subscription could not be read. */
    function histReason(reason) {
      const code = String(reason || "");
      if (code === "http_403") return ["읽기 권한이 없습니다", "FDAI may not read it"];
      if (code === "http_404" || code === "http_401") return ["Azure에서 이 구독을 찾지 못했습니다", "Azure did not find this subscription"];
      if (code === "http_429") return ["Azure의 호출 제한에 걸렸습니다", "Azure limited the number of calls"];
      if (/^http_5/.test(code)) return ["Azure가 오류로 답했습니다", "Azure answered with an error"];
      if (/timeout|timed|deadline/.test(code)) return ["Azure의 답이 늦어 멈췄습니다", "Azure took too long to answer"];
      return ["Azure에서 읽지 못했습니다", "It could not be read from Azure"];
    }

    /** How a run stands over all subscriptions. */
    function histProgress(subs) {
      const own = subs.map((s) => s.progress).filter(Boolean);
      const count = (state) => own.filter((p) => p.state === state).length;
      const open = own.filter((p) => p.state !== "denied" && p.state !== "failed");
      const total = open.reduce((n, p) => n + (p.total_ms || 0), 0);
      const filled = open.reduce((n, p) => n + Math.min(p.filled_ms || 0, p.total_ms || 0), 0);
      return {
        percent: total ? Math.min(100, Math.floor(filled / total * 100)) : 0, added: own.reduce((n, p) => n + (p.added || 0), 0), risky: own.reduce((n, p) => n + (p.risky || 0), 0),
        denied: count("denied"), failed: count("failed"), done: count("done"), all: own.length,
      };
    }

    const HIST_HEALTH_TEXT = {
      activated: ["Azure 상태: 문제 발생", "Azure health: a problem began"], inprogress: ["Azure 상태: 문제 진행 중", "Azure health: the problem goes on"],
      updated: ["Azure 상태: 내용 갱신", "Azure health: updated"], resolved: ["Azure 상태: 문제 해결", "Azure health: resolved"],
    };
    /** Kind of the changed resource. Deleting a resource group reports the group as the kind of everything in it, so the
     * operation comes first. */
    function histType(item) {
      const parts = String(item.operation || "").split("/");
      const type = parts.slice(0, String(parts[parts.length - 1]).toLowerCase() === "action" ? -2 : -1);
      return type.length > 1 && !/health$/i.test(type[0]) ? type.join("/") : String(item.type || "");
    }
    /** Name of a change: what was done to which kind of thing. */
    function histWhat(item, actionText, typeText) {
      const parts = String(item.operation || "").split("/");
      if (/^microsoft\.(resource|service)health$/i.test(parts[0])) {
        const verb = parts[parts.length - 1].toLowerCase() === "action" ? parts[parts.length - 2] : parts[parts.length - 1];
        return HIST_HEALTH_TEXT[String(verb).toLowerCase()] || ["Azure 상태 변경", "Azure health changed"];
      }
      const action = actionText(item.operation);
      const code = histType(item);
      const raw = code.split("/").pop();
      // A kind without a plain name keeps its own, unless the text of the operation already names the thing.
      const isNamed = action[0] !== actionText(["-", "-", ...parts.slice(/^action$/i.test(parts[parts.length - 1]) ? -2 : -1)].join("/"))[0];
      if (isNamed) return action;
      const type = typeText(code) || (raw ? [raw, raw] : null);
      return type ? [`${type[0]} ${action[0]}`, `${type[1]}: ${action[1].toLowerCase()}`] : action;
    }
    // </fdai-ops-history-logic>

    /** Azure types that a change names, by the last part or by the whole path, as `[Korean, English]`. */
    const HIST_TYPES = {
      virtualmachines: ["가상 머신", "Virtual machine"],
      virtualmachinescalesets: ["가상 머신 확장 집합", "Virtual machine scale set"],
      extensions: ["확장", "Extension"],
      runcommands: ["실행 명령", "Run command"],
      disks: ["관리 디스크", "Managed disk"],
      snapshots: ["디스크 스냅샷", "Disk snapshot"],
      images: ["이미지", "Image"],
      galleries: ["이미지 갤러리", "Image gallery"],
      versions: ["이미지 버전", "Image version"],
      restorepointcollections: ["복원 지점 모음", "Restore point collection"],
      restorepoints: ["복원 지점", "Restore point"],
      diskrestorepoints: ["디스크 복원 지점", "Disk restore point"],
      networksecuritygroups: ["네트워크 보안 그룹", "Network security group"],
      securityrules: ["네트워크 보안 규칙", "Network security rule"],
      applicationsecuritygroups: ["애플리케이션 보안 그룹", "Application security group"],
      networkinterfaces: ["네트워크 인터페이스", "Network interface"],
      publicipaddresses: ["공용 IP 주소", "Public IP address"],
      virtualnetworks: ["가상 네트워크", "Virtual network"],
      subnets: ["서브넷", "Subnet"],
      routetables: ["라우팅 테이블", "Route table"],
      routes: ["경로", "Route"],
      loadbalancers: ["로드 밸런서", "Load balancer"],
      azurefirewalls: ["Azure Firewall", "Azure Firewall"],
      firewallpolicies: ["방화벽 정책", "Firewall policy"],
      firewallrules: ["방화벽 규칙", "Firewall rule"],
      applicationgateways: ["Application Gateway", "Application gateway"],
      applicationgatewaywebapplicationfirewallpolicies: ["웹 방화벽 정책", "Web application firewall policy"],
      natgateways: ["NAT Gateway", "NAT gateway"],
      bastionhosts: ["Azure Bastion", "Azure Bastion"],
      virtualnetworkgateways: ["가상 네트워크 게이트웨이", "Virtual network gateway"],
      networkwatchers: ["Network Watcher", "Network Watcher"],
      flowlogs: ["네트워크 흐름 로그", "Network flow log"],
      privatednszones: ["프라이빗 DNS 영역", "Private DNS zone"],
      dnszones: ["DNS 영역", "DNS zone"],
      txt: ["DNS 레코드", "DNS record"],
      cname: ["DNS 레코드", "DNS record"],
      privateendpointconnections: ["프라이빗 엔드포인트 연결", "Private endpoint connection"],
      remotevirtualnetworkpeeringproxies: ["피어링 상대 쪽", "Remote side of a peering"],
      privatelinkserviceproxies: ["프라이빗 엔드포인트 연결", "Private endpoint connection"],
      storageaccounts: ["스토리지 계정", "Storage account"],
      blobservices: ["Blob 서비스", "Blob service"],
      fileservices: ["파일 서비스", "File service"],
      containers: ["Blob 컨테이너", "Blob container"],
      shares: ["파일 공유", "File share"],
      managementpolicies: ["스토리지 수명 주기 정책", "Storage lifecycle policy"],
      vaults: ["Key Vault", "Key Vault"],
      "microsoft.recoveryservices/vaults": ["복구 서비스 볼트", "Recovery Services vault"],
      secrets: ["비밀", "Secret"],
      containerapps: ["컨테이너 앱", "Container app"],
      jobs: ["컨테이너 앱 작업", "Container app job"],
      managedcertificates: ["관리 인증서", "Managed certificate"],
      containergroups: ["컨테이너 인스턴스", "Container instance"],
      registries: ["컨테이너 레지스트리", "Container registry"],
      managedclusters: ["AKS 클러스터", "AKS cluster"],
      flexibleservers: ["PostgreSQL 서버", "PostgreSQL server"],
      configurations: ["서버 설정", "Server setting"],
      databases: ["데이터베이스", "Database"],
      "microsoft.sql/servers": ["SQL 서버", "SQL server"],
      redis: ["Redis 캐시", "Redis cache"],
      databaseaccounts: ["Cosmos DB 계정", "Cosmos DB account"],
      sites: ["웹 앱", "Web app"],
      serverfarms: ["App Service 요금제", "App Service plan"],
      staticsites: ["정적 웹 앱", "Static web app"],
      "microsoft.cognitiveservices/accounts": ["AI 서비스 계정", "AI services account"],
      "microsoft.cognitiveservices/accounts/deployments": ["AI 모델 배포", "AI model deployment"],
      defenderforaisettings: ["AI용 Defender 설정", "Defender setting for AI"],
      roleassignments: ["역할 할당", "Role assignment"],
      virtualnetworkpeerings: ["피어링", "Peering"],
      roledefinitions: ["역할 정의", "Role definition"],
      policyassignments: ["정책 할당", "Policy assignment"],
      policydefinitions: ["정책 정의", "Policy definition"],
      locks: ["리소스 잠금", "Resource lock"],
      federatedidentitycredentials: ["관리 ID의 외부 로그인 연결", "Federated sign-in of a managed identity"],
      workspaces: ["Log Analytics 작업 영역", "Log Analytics workspace"],
      actiongroups: ["경고 작업 그룹", "Alert action group"],
      activitylogalerts: ["활동 로그 경고 규칙", "Activity log alert rule"],
      scheduledqueryrules: ["로그 경고 규칙", "Log alert rule"],
      datacollectionrules: ["데이터 수집 규칙", "Data collection rule"],
      datacollectionendpoints: ["데이터 수집 엔드포인트", "Data collection endpoint"],
      budgets: ["예산", "Budget"],
      pricings: ["Defender 요금제", "Defender plan"],
      datascanners: ["Defender 데이터 검사", "Defender data scanner"],
      automationaccounts: ["자동화 계정", "Automation account"],
      runbooks: ["자동화 Runbook", "Automation runbook"],
      connections: ["Logic App 연결", "Logic App connection"],
      namespaces: ["메시지 네임스페이스", "Messaging namespace"],
      eventsubscriptions: ["이벤트 구독", "Event subscription"],
      systemtopics: ["이벤트 토픽", "Event topic"],
      profiles: ["Front Door 프로필", "Front Door profile"],
      schedules: ["자동 종료 일정", "Auto-shutdown schedule"],
    };
    function histTypeText(type) {
      const code = String(type || "").toLowerCase();
      const last = code.split("/").pop();
      return [code, last].map((key) => (Object.hasOwn(HIST_TYPES, key) ? HIST_TYPES[key] : null)).find(Boolean) || liveTypeText(type);
    }

    let histData = null; // null = not read yet, { ok: false } = could not be read
    let histList = null;
    let histDaysChosen = 0;
    let histListDays = 7;
    let histOnly = "all";
    let histOperation = ""; // one kind of the past changes to review
    let histIdentity = null;
    let histTimer = 0;
    let histReading = null;
    let histDrawn = "";
    const histSay = (pair) => opsTx(pair[0], pair[1]);
    const histDate = (ms, more = {}) => new Intl.DateTimeFormat(opsTx("ko-KR", "en-US"), { timeZone: chgZone(), month: "short", day: "numeric", ...more }).format(new Date(ms));
    const histClock = (ms) => window.fdaiTime.short(ms);
    const histHour = (ms) => new Intl.DateTimeFormat("en-GB", { timeZone: chgZone(), hour: "2-digit", minute: "2-digit" }).format(new Date(ms));
    const histName = (sub) => sub.name || window.fdaiSubscriptionName?.(sub.id || sub.scope) || opsTx("이름을 읽지 못한 구독", "Subscription without a name");
    const histSubs = () => histData?.data?.subscriptions || [];
    const histCount = (n) => Number(n || 0).toLocaleString();

    /* ---- the top: figures and the last 90 days ---- */
    function histDrawTop(parts, data) {
      const subs = data.subscriptions;
      const days = histDays(subs, data.now_ms);
      const chosen = histIsRunning(data.run) ? data.run.days : histChosen(subs);
      const missing = days.reduce((n, d) => n + d.none, 0) * HIST_DAY;
      const known = HIST_DAYS * HIST_DAY - missing;
      const risky = data.risky?.total ?? null;
      const last = Math.max(0, ...subs.flatMap((s) => (s.known || []).filter((k) => k[2] !== "filled").map((k) => k[1])));
      const figures = parts.figures([
        { label: opsTx("기록이 있는 기간", "Time with records"), value: histSay(known >= 60000 ? histSpanText(known) : ["없음", "None"]), note: opsTx("지난 90일 중, 구독 평균", "Of the last 90 days, average of all subscriptions") },
        { label: opsTx("빈 기간", "Time without records"), value: histSay(missing >= 600000 ? histSpanText(missing) : ["없음", "None"]), note: missing >= 600000 ? opsTx("아래에서 채울 수 있습니다", "You can fill it below") : "" },
        { label: opsTx("확인할 지난 변경", "Past changes to review"), value: risky === null ? null : histCount(risky), unit: opsTx("건", ""), note: risky ? opsTx("채운 기록에서 찾았습니다", "Found in the filled records") : "", ...(risky ? { onOpen: () => document.getElementById("histRisky")?.scrollIntoView({ block: "start", behavior: "smooth" }) } : {}) },
        { label: opsTx("마지막으로 읽은 시각", "Last read"), value: last ? histClock(last) : "", note: last && data.now_ms - last > 1800000 ? opsTx("수집이 멈춘 것 같습니다", "The collection seems to have stopped") : "", alert: last > 0 && data.now_ms - last > 1800000 },
      ]);
      const strip = domEl("div", { className: "hist-strip", attrs: { role: "img", "aria-label": opsTx(`지난 90일 중 평균 ${histSay(histSpanText(known))}의 기록이 있습니다`, `Records exist for ${histSay(histSpanText(known))} of the last 90 days on average`) } });
      days.forEach((day, i) => {
        const bar = domEl("span", { className: `hist-day${chosen && HIST_DAYS - i <= chosen && day.none > 0.02 ? " is-chosen" : ""}` });
        ["live", "late", "filled"].forEach((kind) => { if (day[kind] > 0.005) { const part = domEl("i", { className: `hist-${kind}` }); part.style.height = `${day[kind] * 100}%`; bar.append(part); } });
        const said = ["live", "late", "filled", "none"].filter((kind) => day[kind] > 0.005).map((kind) => `${histSay(HIST_KIND_TEXT[kind])} ${Math.round(day[kind] * 100)}%`);
        bar.title = `${histDate(day.to)} · ${said.join(" · ")}`;
        strip.append(bar);
      });
      const legend = domEl("ul", { className: "hist-legend" }, ...Object.entries(HIST_KIND_TEXT).map(([kind, text]) => domEl("li", null, domEl("i", { className: `hist-${kind}` }), histSay(text))));
      const body = domEl("div", { className: "fp-card-body" }, strip,
        domEl("div", { className: "hist-axis" }, domEl("span", { text: histDate(days[0].from) }), domEl("span", { text: opsTx("오늘", "Today") })), legend);
      document.getElementById("histTop").replaceChildren(figures, parts.card({ title: opsTx("지난 90일", "Last 90 days"), count: opsTx(`구독 ${subs.length}개`, `${subs.length} ${subs.length === 1 ? "subscription" : "subscriptions"}`), body }));
    }

    const histChosen = (subs) => {
      const kept = histDaysChosen && histEstimate(subs, histDaysChosen).missingMs > 0;
      return kept ? histDaysChosen : histSuggest(subs);
    };

    /* ---- filling ---- */
    async function histAsk(action, body = {}) {
      try {
        await chgSend(`${HIST_API}/${action}`, body);
      } catch (err) {
        throw Object.assign(err, { userMessage: err.message });
      }
      await loadChangeHistory(true);
    }

    function histSubBadge(parts, sub) {
      const p = histData.data.run && histData.data.run.state ? sub.progress : null;
      if (p && histIsRunning(histData.data.run)) {
        const text = { waiting: ["대기", "Waiting", "neutral"], running: ["읽는 중", "Reading", "human"], done: ["완료", "Done", "live"], denied: ["권한 없음", "No access", "sec"], failed: ["읽지 못함", "Not read", "sec"] }[p.state];
        if (text) return parts.badge(opsTx(text[0], text[1]), text[2]);
      }
      if (sub.check?.state === "denied") return parts.badge(opsTx("권한 필요", "Access needed"), "sec");
      if (sub.check?.state === "failed" || p?.state === "failed") return parts.badge(opsTx("읽지 못함", "Not read"), "sre");
      if (!sub.id) return parts.badge(opsTx("지금은 읽지 않음", "Not read now"), "neutral");
      if (!sub.check) return parts.badge(opsTx("확인 중", "Checking"), "neutral");
      return sub.missing_ms?.[HIST_DAYS] ? parts.badge(opsTx("채울 수 있음", "Can be filled"), "live") : parts.badge(opsTx("빈 기간 없음", "Complete"), "neutral");
    }

    function histSubRow(parts, sub, days) {
      const p = histIsRunning(histData.data.run) ? sub.progress : null;
      const e = histEstimate([sub], days || HIST_DAYS);
      const missing = Number(sub.missing_ms?.[days || HIST_DAYS]) || 0;
      let text = missing ? opsTx(`빈 기간 ${histSpanText(missing)[0]}`, `${histSpanText(missing)[1]} without records`) : opsTx("빈 기간 없음", "No time is missing");
      if (p?.state === "running" && p.reading) text = opsTx(`${histDate(Date.parse(p.reading))} 기록을 읽는 중`, `Reading ${histDate(Date.parse(p.reading))}`) + (p.reason ? ` · ${histSay(histReason(p.reason))}${opsTx(", 잠시 후 다시 시도합니다", ", trying again soon")}` : "");
      else if (sub.check?.state && sub.check.state !== "ok") text += ` · ${histSay(histReason(sub.check.reason))}`;
      else if (p?.state === "failed") text += ` · ${histSay(histReason(p.reason))}`;
      else if (missing && sub.check && !p) text += ` · ${histSay(histTimeText(e.seconds))}`;
      const end = p?.total_ms ? `${Math.min(100, Math.floor((p.filled_ms || 0) / p.total_ms * 100))}%` : "";
      return { badge: histSubBadge(parts, sub), title: histName(sub), sub: text, end, onOpen: (node) => histOpenSub(sub, node) };
    }

    function histDrawFill(parts, data) {
      const subs = data.subscriptions;
      const run = data.run || {};
      const body = domEl("div", { className: "fp-card-body" });
      const denied = subs.filter((s) => s.check?.state === "denied");
      let days = histChosen(subs);
      if (histIsRunning(run)) {
        const p = histProgress(subs);
        const isSilent = run.state === "asked" && data.now_ms - (run.asked_ms || 0) > 60000;
        days = run.days;
        const bar = domEl("i");
        const timeLeft = histTimeLeft(subs, days);
        bar.style.width = `${run.state === "asked" ? 0 : p.percent}%`;
        body.append(
          domEl("div", { className: "hist-bar", attrs: { role: "progressbar", "aria-valuemin": "0", "aria-valuemax": "100", "aria-valuenow": String(run.state === "asked" ? 0 : p.percent), "aria-label": opsTx("기록 채우기 진행", "Progress of the fill") } }, bar),
          domEl("p", { className: `hist-say${isSilent ? " is-problem" : ""}`, attrs: { role: "status" }, text: isSilent
            ? opsTx("수집 프로그램이 아직 요청을 받지 않았습니다. 설정의 자가 진단에서 수집 프로그램이 실행 중인지 확인하세요.", "The collector has not taken the request yet. Check on the diagnostics screen whether it is running.")
            : run.state === "asked" ? opsTx("곧 시작합니다.", "It starts in a moment.")
              : run.state === "stopping" ? opsTx("읽던 것까지만 저장하고 멈춥니다.", "It stops after the part that is being read.")
              : opsTx(`지난 ${days}일의 빈 기간 중 ${p.percent}%를 채웠고 변경 ${histCount(p.added)}건을 추가했습니다.${timeLeft ? ` 남은 시간은 ${histTimeText(timeLeft)[0]}입니다.` : ""} 이 화면을 닫거나 FDAI를 다시 시작해도 이어서 진행합니다.`, `${p.percent}% of the missing time in the last ${days} days is filled, and ${histCount(p.added)} changes were added.${timeLeft ? ` ${histTimeText(timeLeft)[1].replace(/^./, (c) => c.toUpperCase())} left.` : ""} It goes on when you close this page or restart FDAI.`) }),
          run.state === "stopping" ? "" : parts.button({ label: opsTx("멈추기", "Stop"), onClick: () => histAsk("stop") })
        );
      } else {
        if (run.state === "done" || run.state === "stopped") {
          const p = histProgress(subs);
          const left = p.denied + p.failed;
          const when = run.finished_ms ? `${histClock(run.finished_ms)} · ` : "";
          body.append(domEl("p", { className: "hist-say", attrs: { role: "status" }, text: when + (run.state === "stopped"
            ? opsTx(`채우다가 멈췄습니다. 변경 ${histCount(p.added)}건을 추가했고, 다시 시작하면 남은 기간만 읽습니다.`, `The fill was stopped after ${histCount(p.added)} changes. If you start again, only the rest is read.`)
            : opsTx(`지난 ${run.days}일을 채워 변경 ${histCount(p.added)}건을 추가했습니다.${left ? ` 구독 ${left}개는 읽지 못했습니다.` : ""}`, `The last ${run.days} days were filled with ${histCount(p.added)} changes.${left ? ` ${left} ${left === 1 ? "subscription" : "subscriptions"} could not be read.` : ""}`)) }));
        }
        if (!days) {
          const blocked = histEstimate(subs, HIST_DAYS).blocked;
          body.append(blocked
            ? domEl("p", { className: "hist-say", text: opsTx("읽을 수 있는 구독의 기간은 모두 채워졌습니다. 아래 구독은 권한을 주면 채울 수 있습니다.", "Everything that can be read is filled. The subscriptions below can be filled once access is given.") })
            : parts.state(subs.length ? "empty" : "unavailable", subs.length
              ? { title: opsTx("채울 기간이 없습니다", "Nothing is missing"), text: opsTx("지난 90일의 기록이 모두 있습니다.", "The records of the last 90 days are complete.") }
              : { title: opsTx("아직 확인한 구독이 없습니다", "No subscription was checked yet"), text: opsTx("구독을 연결하고 몇 분 뒤에 다시 확인하세요.", "Connect a subscription and check again in a few minutes.") }));
        } else {
          const group = domEl("div", { className: "hist-periods", attrs: { role: "radiogroup", "aria-label": opsTx("채울 기간", "Period to fill") } });
          const suggested = histSuggest(subs);
          HIST_PERIODS.forEach(([value, name]) => {
            const e = histEstimate(subs, value);
            const btn = domEl("button", { className: "hist-period", type: "button", attrs: { role: "radio", "aria-checked": String(value === days), tabindex: value === days ? "0" : "-1", "data-hist-days": String(value) } },
              domEl("strong", { text: histSay(name) + (value === suggested ? opsTx(" · 권장", " · suggested") : "") }),
              domEl("span", { text: e.missingMs ? e.unknown === e.subs ? opsTx("걸리는 시간 확인 중", "Checking how long it takes") : `${histSay(histTimeText(e.seconds))} · ${histSay(histSizeText(e.mb))}` : opsTx("채울 것이 없습니다", "Nothing to fill") }));
            if (!e.missingMs) btn.disabled = true;
            btn.addEventListener("click", () => { histDaysChosen = value; histDraw(true); document.querySelector(`[data-hist-days="${value}"]`)?.focus(); });
            group.append(btn);
          });
          group.addEventListener("keydown", (ev) => {
            const step = { ArrowRight: 1, ArrowDown: 1, ArrowLeft: -1, ArrowUp: -1 }[ev.key];
            if (!step) return;
            ev.preventDefault();
            const open = [...group.querySelectorAll("button:not(:disabled)")];
            open[(open.indexOf(document.activeElement) + step + open.length) % open.length]?.click();
          });
          const e = histEstimate(subs, days);
          body.append(group,
            domEl("p", { className: "hist-say", text: opsTx(
              `구독 ${e.subs}개의 빈 기간을 Azure 활동 로그로 채웁니다. 읽기만 하며, 지난 일로 알림을 보내지 않습니다. 예상 시간과 크기는 일부 기록만 읽고 셈한 값이라 실제와 몇 배까지 다를 수 있습니다.${e.blocked ? ` 구독 ${e.blocked}개는 읽을 수 없어 빠집니다.` : ""}`,
              `The missing time of ${e.subs} ${e.subs === 1 ? "subscription" : "subscriptions"} is filled from the Azure activity log. It only reads, and sends no alert for the past. Time and size are estimated from a few samples, so the real ones can be several times smaller or larger.${e.blocked ? ` ${e.blocked} that cannot be read ${e.blocked === 1 ? "is" : "are"} left out.` : ""}`) }),
            e.rows ? domEl("p", { className: "hist-say", text: histSay(histGrowthText(e.mb, Number(data.database_mb) || 0)) }) : "",
            parts.button({ label: opsTx(`${histSay(HIST_PERIODS.find((x) => x[0] === days)[1])} 채우기`, `Fill the ${histSay(HIST_PERIODS.find((x) => x[0] === days)[1]).toLowerCase()}`), kind: "main", onClick: () => histAsk("start", { days }) }));
        }
      }
      if (subs.length) {
        const order = (s) => (s.check?.state === "denied" ? 0 : s.check?.state === "failed" || s.progress?.state === "failed" ? 1 : s.progress?.state === "running" ? 2 : s.missing_ms?.[HIST_DAYS] ? 3 : 4);
        const rows = [...subs].sort((a, b) => order(a) - order(b)).map((s) => histSubRow(parts, s, days));
        const again = data.check?.is_running
          ? domEl("span", { className: "fp-count", attrs: { role: "status" }, text: opsTx("읽기 권한을 확인하는 중", "Checking the access") })
          : parts.button({ label: opsTx("권한 다시 확인", "Check the access again"), kind: "quiet", onClick: () => histAsk("check") });
        body.append(domEl("div", { className: "hist-subs" },
          domEl("div", { className: "fp-toolbar" }, domEl("h4", { text: denied.length ? opsTx(`구독 ${subs.length}개 · 권한 필요 ${denied.length}개`, `${subs.length} subscriptions · ${denied.length} without access`) : opsTx(`구독 ${subs.length}개`, `${subs.length} ${subs.length === 1 ? "subscription" : "subscriptions"}`) }), domEl("span", { className: "is-end" }, again)),
          parts.list(rows, { page: 10 })));
      }
      body.append(domEl("p", { className: "hist-say", text: opsTx("FDAI의 설정, 승인, 운영 이력, 꺼 둔 알림, 보고서는 Azure에 없으므로 여기서 되살릴 수 없습니다. 이런 기록은 데이터베이스 백업으로 지킵니다.", "Settings, approvals, the audit history, muted alerts and reports of FDAI are not in Azure and cannot be brought back here. The database backup protects them.") }));
      document.getElementById("histFill").replaceChildren(parts.card({ title: opsTx("빈 기간 채우기", "Fill the missing time"), body }));
    }

    async function histReadIdentity() {
      if (histIdentity) return histIdentity;
      const board = await window.FdaiParts.fetchJson("/api/v1/settings/first-discovery").catch(() => null);
      histIdentity = board?.identity || null;
      return histIdentity || {};
    }
    function histCommand(sub, identity) {
      const who = identity.object_id ? `--assignee-object-id ${identity.object_id}${identity.application ? " --assignee-principal-type ServicePrincipal" : ""}` : "--assignee \"<FDAI managed identity>\"";
      return `az role assignment create ${who} --role Reader --scope /subscriptions/${sub.id}`;
    }

    async function histOpenSub(sub, trigger) {
      const parts = window.FdaiParts;
      const isDenied = sub.check?.state === "denied";
      const command = isDenied ? histCommand(sub, await histReadIdentity()) : "";
      const total = { live: 0, late: 0, filled: 0 };
      (sub.known || []).forEach(([from, to, kind]) => { total[kind] += to - from; });
      const gaps = [];
      let at = histData.data.now_ms - HIST_DAYS * HIST_DAY;
      [...(sub.known || []), [histData.data.now_ms, histData.data.now_ms]].forEach(([from, to]) => { if (from - at >= 600000) gaps.push([at, from]); at = Math.max(at, to); });
      const missing = Number(sub.missing_ms?.[HIST_DAYS]) || 0;
      const e = histEstimate([sub], HIST_DAYS);
      const span = (ms) => (ms ? histSay(histSpanText(ms)) : opsTx("없음", "None"));
      parts.drawer.open({
        id: sub.id || sub.scope, title: histName(sub), badge: { text: histSubBadge(parts, sub).textContent, tone: isDenied ? "sec" : "neutral" },
        summary: [isDenied ? opsTx("FDAI에 이 구독의 활동 로그를 읽을 권한이 없습니다. 권한을 주기 전에는 지난 기록을 채울 수 없습니다.", "FDAI may not read the activity log of this subscription, so its past cannot be filled yet.")
          : sub.check?.state === "failed" ? opsTx(`마지막 확인에서 ${histReason(sub.check.reason)[0]}.`, `The last check failed: ${histReason(sub.check.reason)[1]}.`)
            : missing ? opsTx(`지난 90일 중 ${histSpanText(missing)[0]}의 기록이 없습니다.`, `${histSpanText(missing)[1]} of the last 90 days have no record.`)
              : opsTx("지난 90일의 기록이 모두 있습니다.", "The records of the last 90 days are complete.")],
        targets: sub.id ? [{ name: histName(sub), type: opsTx("구독", "Subscription"), ref: `/subscriptions/${sub.id}` }] : [],
        next: isDenied ? {
          text: opsTx("이 구독의 소유자 또는 사용자 액세스 관리자가 아래 명령을 한 번 실행하면 됩니다. 읽기 권한(Reader)만 주며, 적용까지 몇 분 걸릴 수 있습니다.", "An owner or user access administrator of this subscription runs the command below once. It gives read access (Reader) only and can take a few minutes to work.")
            + (command.includes("<FDAI") ? opsTx(" 명령의 꺾쇠 자리에는 FDAI가 쓰는 관리 ID의 개체 ID를 넣으세요.", " Put the object ID of the managed identity of FDAI in the angle brackets.") : ""),
          links: [
            { label: opsTx("명령 복사", "Copy the command"), onClick: () => (typeof window.fdaiCopyText === "function" ? window.fdaiCopyText(command, opsTx("명령", "Command")) : navigator.clipboard.writeText(command)) },
            { label: opsTx("권한 다시 확인", "Check the access again"), onClick: () => histAsk("check") },
          ],
        } : sub.check?.state === "failed" ? {
          text: opsTx("잠시 후 다시 확인하세요. 계속 실패하면 이 구독을 읽을 권한이 있는지 확인하세요.", "Check again in a moment. If it keeps failing, check the access to this subscription."),
          links: [{ label: opsTx("다시 확인", "Check again"), onClick: () => histAsk("check") }],
        } : missing ? {
          text: opsTx("빈 기간은 Azure에 남은 활동 로그로 채울 수 있습니다. 읽기만 하며 알림은 보내지 않습니다.", "The missing time can be filled from the activity log that Azure still keeps. It only reads and sends no alert."),
          links: [{ label: opsTx("채울 기간 고르기", "Choose the time to fill"), onClick: () => {
            parts.drawer.close();
            window.setTimeout(() => document.getElementById("histFill")?.scrollIntoView({ block: "start" }), 80);
          } }],
        } : null,
        sections: [
          ...(isDenied ? [{ title: opsTx("명령", "Command"), node: domEl("code", { className: "hist-command", text: command }) }] : []),
          ...(gaps.length ? [{ title: opsTx("빈 기간", "Missing time"), list: gaps.reverse().slice(0, 30).map(([from, to]) => ({ name: `${histClock(from)} ~ ${histClock(to)}`, sub: span(to - from) })) }] : []),
        ],
        facts: [
          [opsTx("실시간으로 기록", "Recorded live"), span(total.live)],
          [opsTx("나중에 자동으로 읽음", "Read later by itself"), span(total.late)],
          [opsTx("Azure 기록으로 채움", "Filled from Azure"), span(total.filled)],
          [opsTx("하루에 남는 변경", "Changes a day"), sub.check?.state === "ok" ? opsTx(`약 ${histCount(sub.check.rows_a_day)}건`, `about ${histCount(sub.check.rows_a_day)}`) : "", sub.check ? opsTx("읽을 수 있어야 계산됩니다", "It can be estimated once the log can be read") : opsTx("아직 확인하지 못했습니다", "Not checked yet")],
          [opsTx("3개월을 채우는 시간", "Time to fill 3 months"), missing && sub.check?.state === "ok" ? histSay(histTimeText(e.seconds)) : "", missing ? opsTx("읽을 수 있어야 계산됩니다", "It can be estimated once the log can be read") : opsTx("채울 것이 없습니다", "Nothing to fill")],
          [opsTx("권한 확인 시각", "Access checked"), sub.check?.checked_ms ? histClock(sub.check.checked_ms) : "", opsTx("아직 확인하지 못했습니다", "Not checked yet")],
        ],
        context: { source_domain: "operations", source_panel: HIST_PANEL, entity_kind: "azure_subscription", entity_id: sub.id || sub.scope },
      }, trigger);
    }

    /* ---- the changes ---- */
    const histTitle = (item) => histSay(histWhat(item, liveOperationText, histTypeText));
    function histRow(parts, item) {
      const marks = [];
      if (item.count > 1) marks.push(opsTx(`${item.count}번`, `${item.count} times`));
      if (item.is_filled) marks.push(histSay(HIST_KIND_TEXT.filled));
      const sev = item.risk && OPS_SEVERITY_TEXT[item.risk] ? parts.badge(histSay(OPS_SEVERITY_TEXT[item.risk]), item.risk === "critical" ? "sec" : "sre") : null;
      return { badge: sev, title: `${chgLeaf(item.resource)} · ${histTitle(item)}`, sub: [histSay(liveCallerText(item.caller)), ...marks].join(" · "), end: histHour(item.at_ms), onOpen: (node) => histOpenChange(item, node) };
    }

    function histOpenChange(item, trigger) {
      const names = Array.isArray(item.changed?.names) ? item.changed.names : [];
      const isHealth = /^microsoft\.(resource|service)health\//i.test(item.operation);
      window.FdaiParts.drawer.open({
        id: item.id, title: histTitle(item), badge: item.is_filled ? { text: opsTx("채운 기록", "Filled record"), tone: "human" } : { text: opsTx("실시간 기록", "Live record"), tone: "neutral" },
        summary: [
          item.count > 1 ? opsTx(`${histClock(item.first_ms)}부터 ${histHour(item.at_ms)}까지 ${item.count}번 있었던 일입니다.`, `It happened ${item.count} times from ${histClock(item.first_ms)} to ${histHour(item.at_ms)}.`) : opsTx(`${histClock(item.at_ms)}에 있었던 일입니다.`, `It happened on ${histClock(item.at_ms)}.`),
          item.is_filled ? opsTx("FDAI가 보지 못한 때의 일이라 나중에 Azure 활동 로그에서 채웠습니다. 알림은 보내지 않았습니다.", "FDAI was not watching then, so it was filled later from the Azure activity log. No alert was sent.") : "",
        ].filter(Boolean),
        targets: [{ name: chgLeaf(item.resource), type: histSay(histTypeText(histType(item)) || [histType(item), histType(item)]), ref: item.resource }],
        next: item.risk ? { text: opsTx("담당자가 의도한 변경인지 확인하세요. 의도하지 않았다면 지금 설정을 확인하고 되돌리세요.", "Ask whether this change was intended. If not, check the current settings and undo it.") } : null,
        facts: [
          [opsTx("시각", "Time"), histClock(item.at_ms)],
          [opsTx("실행한 계정", "Done by"), histSay(liveCallerText(item.caller))],
          [opsTx("바뀐 설정", "Changed settings"), names.join(", "), isHealth ? opsTx("설정 변경이 아닙니다", "Not a change of settings") : item.is_filled ? opsTx("Azure는 바뀐 설정을 14일 동안만 보관합니다", "Azure keeps the changed settings for 14 days only") : opsTx("이 기록에는 남지 않았습니다", "This record does not name them")],
          ...(item.changed?.power ? [[opsTx("전원 상태", "Power state"), String(item.changed.power).replace(/^PowerState\//i, "")]] : []),
          [opsTx("기록 방법", "How it was recorded"), histSay(HIST_KIND_TEXT[item.is_filled ? "filled" : "live"])],
          [opsTx("횟수", "Count"), String(item.count)],
        ],
        refs: [[opsTx("Azure 작업", "Azure operation"), item.operation], [opsTx("Azure 결과", "Azure result"), item.status], [opsTx("리소스 경로", "Resource path"), item.resource]],
        context: { source_domain: "operations", source_panel: HIST_PANEL, entity_kind: "azure_resource", entity_id: item.resource, event_type: item.operation },
      }, trigger);
    }

    function histDrawRisky(parts, data) {
      const { kinds = [], total = 0 } = data.risky || {};
      const box = document.getElementById("histRisky");
      if (!kinds.length) return box.replaceChildren();
      const row = (kind) => ({
        badge: parts.badge(histSay(OPS_SEVERITY_TEXT[kind.risk] || [kind.risk, kind.risk]), kind.risk === "critical" ? "sec" : "sre"),
        title: histTitle(kind),
        sub: opsTx(`리소스 ${histCount(kind.resources)}개 · 마지막 ${histClock(kind.at_ms)}`, `${histCount(kind.resources)} ${kind.resources === 1 ? "resource" : "resources"} · last ${histClock(kind.at_ms)}`),
        end: opsTx(`${histCount(kind.count)}건`, histCount(kind.count)),
        onOpen: () => histShowKind(kind.operation),
      });
      const body = domEl("div", { className: "fp-card-body" },
        domEl("p", { className: "hist-say", text: opsTx("그때 FDAI가 보고 있었다면 알림을 보냈을 변경입니다. 지난 일이라 알림 대신 여기에 모았습니다.", "FDAI would have sent an alert for these had it been watching. They are past, so they are listed here instead.") }),
        parts.list(kinds.map(row), { page: 5 }));
      return box.replaceChildren(parts.card({ title: opsTx("확인할 지난 변경", "Past changes to review"), count: opsTx(`${histCount(total)}건`, histCount(total)), body }));
    }

    /* One kind of the past changes opens as the list below, for the whole time that can be filled. */
    function histShowKind(operation) {
      [histOperation, histOnly, histListDays] = [operation, "risky", HIST_DAYS];
      loadHistoryList();
      document.getElementById("histList").scrollIntoView({ block: "start", behavior: "smooth" });
    }

    function histDrawList(parts) {
      const body = domEl("div", { className: "fp-card-body" });
      const periods = [[1, ["오늘", "Last day"]], ...HIST_PERIODS];
      const only = { all: ["모든 변경", "All changes"], filled: ["채운 기록만", "Filled only"], risky: ["확인할 변경만", "To review only"] };
      body.append(domEl("div", { className: "fp-toolbar" },
        parts.chips({ label: opsTx("기간", "Period"), active: histListDays, items: periods.map(([key, text]) => ({ key, label: histSay(text) })), onChange: (key) => { histListDays = key; loadHistoryList(); } }),
        parts.chips({ label: opsTx("종류", "Kind"), active: histOnly, items: Object.entries(only).map(([key, text]) => ({ key, label: histSay(text) })), onChange: (key) => { histOnly = key; histOperation = ""; loadHistoryList(); } })));
      if (histOperation) body.append(domEl("div", { className: "hist-kind" }, domEl("strong", { text: histTitle(histData?.data?.risky?.kinds?.find((kind) => kind.operation === histOperation) || { operation: histOperation }) }), parts.button({ label: opsTx("모든 종류 보기", "Show all kinds"), onClick: () => { histOperation = ""; loadHistoryList(); } })));
      const items = histList?.items || [];
      if (!histList) body.append(parts.loading(4));
      else if (histList.error && !items.length) body.append(parts.failure(histList.error, () => loadHistoryList()));
      else if (!items.length) body.append(parts.state("empty", { title: opsTx("이 기간에 남은 변경이 없습니다", "No change is recorded for this period"), text: histOnly === "all" ? opsTx("빈 기간이 있으면 위에서 채울 수 있습니다.", "If time is missing, you can fill it above.") : opsTx("위에서 다른 종류를 고르세요.", "Choose another kind above.") }));
      else {
        const days = new Map();
        items.forEach((item) => { const day = chgDay(item.at_ms); if (!days.has(day)) days.set(day, []); days.get(day).push(item); });
        days.forEach((list) => body.append(domEl("h4", { className: "hist-date", text: histDate(list[0].at_ms, { weekday: "short" }) }), parts.list(list.map((item) => histRow(parts, item)), { page: 12 })));
        if (histList.next) body.append(domEl("div", { className: "hist-more" }, parts.button({ label: opsTx("이전 변경 더 보기", "Show earlier changes"), onClick: () => loadHistoryList(histList.next) })));
      }
      document.getElementById("histList").replaceChildren(parts.card({ title: opsTx("변경 목록", "Changes"), body }));
    }

    async function loadHistoryList(before = 0) {
      const parts = window.FdaiParts;
      const wanted = () => `${histListDays}|${histOnly}|${histOperation}`;
      const asked = wanted();
      if (!before) { histList = null; histDrawList(parts); }
      const scope = currentSub === "all" ? "" : histSubs().find((s) => [s.id, s.scope, s.name].some((v) => v && matchesSub(v)))?.scope || "";
      const query = new URLSearchParams({ days: String(histListDays), only: histOnly, ...(histOperation ? { operation: histOperation } : {}), ...(scope ? { scope } : {}), ...(before ? { before_ms: String(before) } : {}) });
      let answer;
      try {
        const page = await parts.fetchJson(`${HIST_API}/changes?${query}`);
        answer = { items: [...(before ? histList?.items || [] : []), ...page.items], next: page.next_before_ms };
      } catch (err) {
        if (before) throw err;
        answer = { items: [], error: err };
      }
      if (asked !== wanted()) return;
      histList = answer;
      histDrawList(parts);
      parts.drawer.syncLink();
    }

    /* ---- reading and drawing ---- */
    function histDraw(force = false) {
      const parts = window.FdaiParts;
      if (!parts || !document.getElementById("histTop")) return;
      if (!histData) return document.getElementById("histTop").replaceChildren(parts.loading(4));
      if (!histData.ok) {
        ["histFill", "histRisky"].forEach((id) => document.getElementById(id).replaceChildren());
        return document.getElementById("histTop").replaceChildren(parts.failure(histData.error, () => loadChangeHistory(true)));
      }
      // The same answer must not take the focus or the opened rows away.
      const now = JSON.stringify([{ ...histData.data, now_ms: Math.floor(histData.data.now_ms / 60000) }, histDaysChosen, document.documentElement.lang]);
      if (!force && now === histDrawn) return undefined;
      histDrawn = now;
      histDrawTop(parts, histData.data);
      histDrawFill(parts, histData.data);
      histDrawRisky(parts, histData.data);
      return undefined;
    }

    async function loadChangeHistory(force = false) {
      if (activePanelId() !== HIST_PANEL || !window.FdaiParts) return;
      if (histReading && !force) return;
      clearTimeout(histTimer);
      const wasRunning = histIsRunning(histData?.data?.run);
      if (!histData) histDraw();
      const mine = window.FdaiParts.fetchJson(HIST_API).then((data) => ({ ok: true, data }), (error) => ({ ok: false, error }));
      histReading = mine;
      const answer = await mine;
      if (histReading !== mine) return;
      histReading = null;
      // One failed reading while the work goes on does not empty the screen.
      if (answer.ok || !histData?.ok) histData = answer;
      histDraw();
      const run = histData.data?.run;
      if (!histList || (wasRunning && !histIsRunning(run))) loadHistoryList();
      window.FdaiParts.drawer.syncLink();
      const isBusy = histIsRunning(run) || histData.data?.check?.is_running;
      histTimer = setTimeout(() => { if (document.visibilityState === "visible") loadChangeHistory(); }, isBusy ? 4000 : 60000);
    }

    function histOpenLink(id) {
      const key = String(id || "").toLowerCase();
      const sub = histSubs().find((s) => [s.id, s.scope].some((v) => String(v || "").toLowerCase() === key));
      if (sub) return histOpenSub(sub, null);
      const item = (histList?.items || []).find((x) => x.id === key);
      return item ? histOpenChange(item, null) : false;
    }
    function startChangeHistory() {
      window.FdaiParts?.drawer.onLink(HIST_PANEL, histOpenLink);
      window.fdaiSubscriptionsRead?.().then(() => histDraw(true));
      loadChangeHistory();
    }
    if (window.FdaiParts) startChangeHistory();
    else document.addEventListener("DOMContentLoaded", startChangeHistory, { once: true });
    window.addEventListener("fdai:panelchange", () => loadChangeHistory());
    document.addEventListener("visibilitychange", () => { if (document.visibilityState === "visible" && histData) loadChangeHistory(); });
    document.getElementById("opsSubFilter")?.addEventListener("change", () => { if (activePanelId() === HIST_PANEL) loadHistoryList(); });
    ["fdai:locale-change", "fdai:i18n-ready", "fdai:timezone-change"].forEach((name) => window.addEventListener(name, () => {
      if (activePanelId() !== HIST_PANEL || !histData) return;
      histDraw(true);
      if (histList) histDrawList(window.FdaiParts);
    }));
