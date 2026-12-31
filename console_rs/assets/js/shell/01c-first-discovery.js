// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

  // First resource discovery of a new installation. Everything shown comes from Core through
  // GET /api/v1/settings/first-discovery; a value that Core has not measured is left out, never
  // shown as zero. See console-first-discovery.md.
  function initFirstDiscovery() {
    const URL_BOARD = "/api/v1/settings/first-discovery";
    const NONE = "fdai:first-discovery:none";
    const SMALL = "fdai:first-discovery:small";
    const SEEN = "fdai:first-discovery:seen";
    const ROW = 48;
    const SQUARES = 132;
    const AGAIN_MS = 3000;
    const RARELY_MS = 60000;
    const memory = (store, key, value) => {
      try {
        if (value === undefined) return store.getItem(key) || "";
        store.setItem(key, value);
      } catch (_e) { /* storage can be off */ }
      return "";
    };
    if (memory(sessionStorage, NONE)) return;

    const CATEGORIES = {
      compute: ["컴퓨트", "Compute"], network: ["네트워크", "Network"], data: ["데이터·스토리지", "Data and storage"],
      security: ["권한·보안", "Access and security"], other: ["모니터링·기타", "Monitoring and other"]
    };
    const LINKS = {
      contains: ["포함", "Contains"], attached_to: ["연결됨", "Attached to"], authorization_targets: ["권한 부여", "Grants access"],
      depends_on: ["의존", "Depends on"], peered_with: ["네트워크 피어링", "Peered with"], routes_to: ["전달", "Routes to"],
      emits_to: ["로그 전송", "Sends logs to"]
    };
    const TYPES = {
      "managed-identity": ["관리 ID", "Managed identity"], "network.interface": ["네트워크 인터페이스", "Network interface"],
      "network.nsg": ["네트워크 보안 그룹", "Network security group"], "compute.container-app": ["컨테이너 앱", "Container app"],
      "network.private-endpoint": ["프라이빗 엔드포인트", "Private endpoint"], "network.private-dns-zone": ["프라이빗 DNS 영역", "Private DNS zone"],
      "network.private-dns-zone-link": ["프라이빗 DNS 연결", "Private DNS link"], "observability.network-monitor": ["Network Watcher", "Network Watcher"],
      "network.vnet": ["가상 네트워크", "Virtual network"], "container-registry": ["컨테이너 레지스트리", "Container registry"],
      "network.public-ip": ["공용 IP", "Public IP"], "compute.vm": ["가상 머신", "Virtual machine"], disk: ["디스크", "Disk"],
      "log-workspace": ["Log Analytics 작업 영역", "Log Analytics workspace"], "object-storage": ["스토리지 계정", "Storage account"],
      "network.load-balancer": ["부하 분산 장치", "Load balancer"], "compute.container-app-environment": ["컨테이너 앱 환경", "Container app environment"],
      "compute.container-app-job": ["컨테이너 앱 작업", "Container app job"], "workflow.logic-app": ["Logic App", "Logic app"],
      "workflow.api-connection": ["API 연결", "API connection"], "action-group": ["작업 그룹", "Action group"],
      "application-insights": ["Application Insights", "Application Insights"], "network.route-table": ["경로 테이블", "Route table"],
      "network.nat-gateway": ["NAT 게이트웨이", "NAT gateway"], "network.dns-zone": ["DNS 영역", "DNS zone"],
      "network.virtual-network-gateway": ["가상 네트워크 게이트웨이", "Virtual network gateway"],
      "network.application-gateway": ["애플리케이션 게이트웨이", "Application gateway"], "network.firewall": ["방화벽", "Firewall"],
      "secret-store": ["Key Vault", "Key vault"], "postgresql-server": ["PostgreSQL 서버", "PostgreSQL server"],
      "kubernetes-cluster": ["Kubernetes 클러스터", "Kubernetes cluster"], "compute.vm-scale-set": ["가상 머신 확장 집합", "VM scale set"],
      "app-service-plan": ["App Service 요금제", "App Service plan"], "compute.function": ["함수 앱", "Function app"],
      "llm-endpoint": ["AI 모델 엔드포인트", "AI model endpoint"], "ai-project": ["AI 프로젝트", "AI project"],
      "backup-vault": ["백업 볼트", "Backup vault"], "event-grid-topic": ["Event Grid 토픽", "Event Grid topic"],
      "managed-certificate": ["관리 인증서", "Managed certificate"], "compute.vm-shutdown-schedule": ["VM 종료 예약", "VM shutdown schedule"]
    };
    const STATUSES = {
      scanning: ["탐색 중", "Reading"], done: ["완료", "Done"], waiting: ["대기", "Waiting"],
      denied: ["권한 없음", "No access"], failed: ["읽지 못함", "Not read"]
    };
    // Addresses without which nothing can be read, by their id in the list of outside addresses.
    const NEEDED = ["entra-sign-in", "azure-identity", "azure-identity-service", "azure-resources"];
    const PATHS_MS = 10000;
    const RANK = { scanning: 0, denied: 1, failed: 1, waiting: 2, done: 3 };
    const RELATION_STEPS = {
      groups: ["리소스 그룹 읽는 중", "Reading resource groups"], details: ["상세 정보 읽는 중", "Reading details"],
      access: ["권한 읽는 중", "Reading access"], changes: ["최근 변경 읽는 중", "Reading recent changes"],
      security: ["보안 설정 읽는 중", "Reading security"], inherited_access: ["상속 권한 계산 중", "Working out inherited access"],
      settings: ["세부 설정 읽는 중", "Reading settings"], saving: ["저장 중", "Saving"]
    };

    const esc = escapeShellHtml;
    const say = (pair) => tUi(pair[0], pair[1]);
    const isEnglish = () => tUi("ko", "en") === "en";
    const count = (n) => Number(n || 0).toLocaleString(tUi("ko-KR", "en-US"));
    const things = (n, ko, one, many) => tUi(`${count(n)}${ko}`, `${count(n)} ${Number(n) === 1 ? one : many}`);
    const typeName = (type) => (TYPES[type] ? say(TYPES[type]) : String(type || "").replace(/^microsoft\./, ""));
    const colour = (category) => `var(--fdisc-c${Number(category) || 0})`;
    // A long name keeps its end, where most names differ.
    const ends = (name) => {
      const letters = Array.from(String(name || ""));
      const tail = Math.min(12, Math.floor(letters.length / 2));
      const cut = letters.length - tail;
      return `<span class="fdisc-name" title="${esc(name)}"><span>${esc(letters.slice(0, cut).join(""))}</span><b>${esc(letters.slice(cut).join(""))}</b></span>`;
    };

    let dialog = null;
    let dock = null;
    let board = null;
    let timer = 0;
    let later = AGAIN_MS;
    let clock = 0;
    let filter = "all";
    let following = true;
    let selected = "";
    let detail = null;
    let feedKey = "";
    let ageMs = 0;
    let pace = { share: -1, elapsed: 0 };
    let announced = "";
    let askedPaths = 0;
    const rows = new Map();

    const $ = (part) => dialog.querySelector(`[data-fdisc="${part}"]`);
    const put = (node, text) => { if (node && node.textContent !== String(text)) node.textContent = text; };
    const isDone = () => board.state === "complete";
    const elapsedMs = () => Math.max(0, (board.finished_ms || Date.now() - ageMs) - board.started_ms);
    const nameOf = (sub) => sub.name || sub.id;
    const matches = (sub, key) => key === "all" || sub.status === key || (key === "denied" && sub.status === "failed");

    function duration(ms) {
      const seconds = Math.max(0, Math.round(ms / 1000));
      if (seconds < 60) return tUi(`${seconds}초`, `${seconds} s`);
      const rest = seconds % 60;
      return tUi(`${Math.floor(seconds / 60)}분${rest ? ` ${rest}초` : ""}`, `${Math.floor(seconds / 60)} min${rest ? ` ${rest} s` : ""}`);
    }

    // The time left follows from the time that the measured share took.
    function timeLeft() {
      if (isDone()) return tUi("완료", "Done");
      if (board.problem) return tUi("다시 시도하는 중", "Trying again");
      if (pace.share < 0.12 || pace.elapsed < 2000) return tUi("시간 계산 중", "Working out the time");
      const total = pace.elapsed / pace.share;
      if (elapsedMs() > total * 1.2) return tUi("예상보다 오래 걸리는 중", "Taking longer than expected");
      const seconds = Math.max(5, Math.ceil((total - elapsedMs()) / 5000) * 5);
      const text = duration((seconds > 90 ? Math.ceil(seconds / 60) * 60 : seconds) * 1000);
      return tUi(`약 ${text} 남음`, `About ${text} left`);
    }

    function build() {
      const label = (ko, en) => esc(tUi(ko, en));
      const steps = [["구독 확인", "Subscriptions"], ["리소스 찾기", "Resources"], ["관계 연결", "Relations"], ["규칙 점검", "Rule check"]];
      dialog.innerHTML = `
        <div class="fdisc-head"><div><h2 id="fdiscTitle" data-fdisc="title" tabindex="-1" autofocus></h2><p data-fdisc="lead"></p></div>
          <button type="button" class="cs-btn" data-fdisc="small"></button></div>
        <div class="fdisc-over"><strong><span data-fdisc="percent"></span><small>%</small></strong>
          <ol class="fdisc-steps">${steps.map((s, i) => `<li data-fdisc="step${i}"><i></i><b>${esc(say(s))}</b><span></span></li>`).join("")}</ol>
          <p><b data-fdisc="left"></b><span data-fdisc="elapsed"></span></p></div>
        <p class="fdisc-problem" data-fdisc="problem" role="status" hidden></p>
        <div class="fdisc-body">
          <div class="fdisc-list">
            <div class="fdisc-bar"><input type="search" data-fdisc="find" autocomplete="off" aria-label="${label("구독 이름 또는 ID 찾기", "Find a subscription by name or ID")}" placeholder="${label("구독 이름 또는 ID", "Subscription name or ID")}">
              <div role="group" data-fdisc="filters" aria-label="${label("상태로 거르기", "Filter by status")}">${["all", "scanning", "done", "waiting", "denied"].map((key) => `<button type="button" data-filter="${key}" aria-pressed="${key === filter}">${esc(key === "all" ? tUi("전체", "All") : say(STATUSES[key]))} <b></b></button>`).join("")}</div></div>
            <ul class="fdisc-key" data-fdisc="key">${(board.category_ids || []).map((id, i) => `<li><i style="background:${colour(i)}"></i>${esc(say(CATEGORIES[id] || [id, id]))} <b></b></li>`).join("")}</ul>
            <div class="fdisc-strip" data-fdisc="strip" aria-hidden="true"></div>
            <div class="fdisc-cols" aria-hidden="true"><span>${label("구독", "Subscription")}</span><span>${label("리소스 종류와 수", "Resource types")}</span><span>${label("찾은 수", "Found")}</span><span>${label("상태", "Status")}</span></div>
            <div class="fdisc-board" data-fdisc="board"><div class="fdisc-rows" data-fdisc="rows"></div><p class="fdisc-none" data-fdisc="none" hidden></p></div>
          </div>
          <div class="fdisc-one">
            <div class="fdisc-top"><div><h3 data-fdisc="name"></h3><p data-fdisc="facts"></p></div><button type="button" class="cs-btn" data-fdisc="follow">${label("자동으로 따라가기", "Follow along")}</button></div>
            <div class="fdisc-groups" data-fdisc="groups"></div>
            <div class="fdisc-live"><h3 data-fdisc="feedTitle"></h3><ul data-fdisc="feed"></ul></div>
          </div>
        </div>
        <div class="fdisc-foot"><span data-fdisc="note"></span><a class="cs-btn" data-fdisc="past" href="/operations/change-history" hidden>${label("지난 변경 기록 채우기", "Fill in past changes")}</a><a class="cs-btn" data-fdisc="setup" href="/governance/rules?tab=watch" hidden>${label("탐지에 필요한 설정 하기", "Set up what detection needs")}</a><button type="button" class="cs-btn" data-fdisc="go"></button></div>
        <div class="fdisc-tip" data-fdisc="tip" hidden></div><div class="fdisc-say" data-fdisc="say" aria-live="polite" aria-atomic="true"></div>`;
      rows.clear();
      feedKey = "";
      if (detail) detail.drawn = "";
      $("small").addEventListener("click", leave);
      $("setup").addEventListener("click", leave);
      $("past").addEventListener("click", leave);
      $("go").addEventListener("click", () => {
        const done = isDone();
        leave();
        if (done) window.location.assign("/");
      });
      $("find").addEventListener("input", drawRows);
      $("filters").addEventListener("click", (event) => {
        const button = event.target.closest("[data-filter]");
        if (!button) return;
        filter = button.dataset.filter;
        $("filters").querySelectorAll("button").forEach((b) => b.setAttribute("aria-pressed", String(b === button)));
        drawRows();
      });
      $("rows").addEventListener("click", (event) => {
        const row = event.target.closest(".fdisc-row");
        if (!row) return;
        following = false;
        select(row.dataset.id);
      });
      $("board").addEventListener("pointerleave", drawRows);
      $("follow").addEventListener("click", () => {
        following = !following;
        draw();
      });
      $("groups").addEventListener("pointermove", showTip);
      $("groups").addEventListener("pointerleave", () => { $("tip").hidden = true; });
      $("groups").addEventListener("click", copyCommand);
    }

    function select(id) {
      if (id !== selected) {
        selected = id;
        detail = null;
        feedKey = "";
        $("groups").scrollTop = 0;
      }
      draw();
      loadDetail();
    }

    function follow() {
      const subs = board.subscriptions;
      const current = subs.find((s) => s.id === selected);
      if (current && !following) return;
      const left = (s) => (s.expected || 0) - s.found;
      const reading = subs.filter((s) => s.status === "scanning").sort((a, b) => left(b) - left(a))[0];
      const largest = subs.slice().sort((a, b) => b.found - a.found)[0];
      const next = current && current.status === "scanning" ? current : reading || (current && current.found ? current : largest);
      if (next && next.id !== selected) {
        selected = next.id;
        detail = null;
        feedKey = "";
      }
    }

    async function loadDetail() {
      const sub = board && board.subscriptions.find((s) => s.id === selected);
      if (!sub || (!sub.found && !sub.groups)) return;
      if (detail && detail.loading) return;
      const mark = [board.id, sub.status, sub.found, sub.expected, board.relations.found].join();
      if (detail && detail.mark === mark) return;
      const mine = detail || { id: selected, items: [], groups: [], links: {}, drawn: "" };
      detail = mine;
      mine.loading = true;
      try {
        for (;;) {
          const place = mine.reading === undefined ? "" : `&reading=${mine.reading}&after=${mine.items.length}`;
          const response = await fetch(`${URL_BOARD}/subscription?id=${encodeURIComponent(mine.id)}${place}`, { cache: "reload" });
          if (!response.ok) throw new Error(String(response.status));
          const page = await response.json();
          if (detail !== mine) return;
          if (page.reading !== mine.reading || page.run !== mine.run || page.after < mine.items.length) mine.items = [];
          mine.reading = page.reading;
          mine.run = page.run;
          mine.items.push(...page.items);
          mine.groups = page.groups;
          mine.links = page.links || {};
          mine.listed = page.listed;
          if (!page.items.length || mine.items.length >= page.listed) break;
        }
        mine.mark = mark;
        mine.failures = 0;
      } catch (_e) { mine.failures = (mine.failures || 0) + 1; } finally {
        mine.loading = false;
      }
      if (detail !== mine || !dialog.open) return;
      drawOne();
      // The state can move on while a page loads. After the last poll nothing else asks again.
      if (mine.mark === mark) loadDetail();
      else if (isDone() && mine.failures < 5) window.setTimeout(loadDetail, 3000);
    }

    function drawSteps() {
      const subs = board.subscriptions;
      const at = ["checking", "resources", "relations", "rules", "done"].indexOf(board.stage);
      const blocked = subs.filter((s) => matches(s, "denied")).length;
      const found = subs.reduce((sum, s) => sum + s.found, 0);
      const wait = tUi("대기", "Waiting");
      const relations = board.relations;
      const rules = {
        waiting: at < 3 ? wait : tUi("곧 시작", "Starting"), running: tUi("점검 중", "Checking"), off: tUi("사용 안 함", "Off"),
        failed: tUi("점검하지 못함", "Not checked"),
        done: board.rules.resources_checked == null ? tUi("완료", "Done") : things(board.rules.resources_checked, "개 점검", "checked", "checked")
      };
      const texts = [
        at < 1 ? tUi("목록과 권한 확인 중", "Checking list and access")
          : tUi(`${subs.length - blocked}개 가능${blocked ? `, ${blocked}개 권한 없음` : ""}`, `${subs.length - blocked} readable${blocked ? `, ${blocked} without access` : ""}`),
        at < 1 ? wait : at > 1 || board.expected == null ? things(found, "개", "resource", "resources") : `${count(found)} / ${things(board.expected, "개", "resource", "resources")}`,
        relations.found ? `${things(relations.found, "개", "relation", "relations")}${relations.partial ? tUi(" · 일부만 읽음", " · partly read") : ""}`
          : at === 2 ? say(RELATION_STEPS[board.step] || RELATION_STEPS.groups) : at > 2 ? tUi("읽지 못함", "Not read") : wait,
        rules[board.rules.state] || wait
      ];
      texts.forEach((text, i) => {
        const node = $(`step${i}`);
        const share = i < at ? 1 : i === at ? (board.stage_share || 0) : 0;
        node.className = i < at ? "is-done" : i === at ? "is-on" : "";
        node.firstElementChild.style.setProperty("--w", `${share * 100}%`);
        put(node.lastElementChild, text);
      });
    }

    function drawRows() {
      const subs = board.subscriptions;
      const largest = Math.max(1, ...subs.map((s) => Math.max(s.expected || 0, s.found)));
      const words = $("find").value.trim().toLowerCase();
      const strip = $("strip");
      // One square per subscription says something only when there are several.
      strip.hidden = subs.length < 2;
      while (strip.children.length < subs.length) strip.appendChild(document.createElement("i"));
      while (strip.children.length > subs.length) strip.lastElementChild.remove();
      const shown = [];
      subs.forEach((sub, index) => {
        let row = rows.get(sub.id);
        if (!row) {
          row = document.createElement("button");
          row.type = "button";
          row.dataset.id = sub.id;
          row.innerHTML = `<span><span></span><small></small></span><u>${board.category_ids.map((_, i) => `<i style="background:${colour(i)}"></i>`).join("")}</u><em></em><span class="fdisc-state"></span>`;
          $("rows").appendChild(row);
          rows.set(sub.id, row);
        }
        const status = say(STATUSES[sub.status] || STATUSES.waiting);
        const mark = [sub.name, sub.status, sub.found, sub.expected, sub.groups, largest, sub.id === selected].join("|");
        if (row.dataset.mark !== mark) {
          row.dataset.mark = mark;
          row.className = `fdisc-row is-${sub.status}`;
          row.setAttribute("aria-pressed", String(sub.id === selected));
          const [title, bar, found, state] = row.children;
          title.firstElementChild.innerHTML = ends(nameOf(sub));
          put(title.lastElementChild, [sub.name ? sub.id.slice(0, 8) : tUi("이름을 읽을 수 없음", "Name not readable"),
            sub.groups ? tUi(`리소스 그룹 ${sub.groups}개`, `${sub.groups} resource group${sub.groups === 1 ? "" : "s"}`) : ""].filter(Boolean).join(" · "));
          const size = Math.max(sub.expected || 0, sub.found);
          bar.hidden = !size;
          bar.style.width = `${Math.max(3, size / largest * 100)}%`;
          sub.categories.forEach((n, i) => { bar.children[i].style.width = `${size ? n / size * 100 : 0}%`; });
          put(found, sub.found || sub.status === "done" ? count(sub.found) : "");
          put(state, status);
        }
        strip.children[index].className = `is-${sub.status}`;
        const hit = matches(sub, filter) && (!words || nameOf(sub).toLowerCase().includes(words) || sub.id.toLowerCase().includes(words));
        row.hidden = !hit;
        if (hit) shown.push(sub);
      });
      rows.forEach((row, id) => {
        if (subs.some((s) => s.id === id)) return;
        row.remove();
        rows.delete(id);
      });
      // Rows keep their place under the pointer, so that a click hits the row it was aimed at.
      const area = $("rows");
      const hold = $("board").matches(":hover") && area.dataset.shown === String(shown.length);
      if (!hold) {
        const place = new Map(subs.map((s, i) => [s.id, i]));
        shown.sort((a, b) => RANK[a.status] - RANK[b.status]
          || (a.status !== "done" ? 0 : isDone() ? b.found - a.found : (b.finished_ms || 0) - (a.finished_ms || 0))
          || place.get(a.id) - place.get(b.id));
        shown.forEach((sub, i) => { rows.get(sub.id).style.transform = `translateY(${i * ROW}px)`; });
        area.dataset.shown = String(shown.length);
        area.style.height = `${shown.length * ROW}px`;
      }
      $("none").hidden = shown.length > 0;
      put($("none"), subs.length ? tUi("조건에 맞는 구독이 없습니다.", "No subscription matches.") : tUi("구독 목록을 읽고 있습니다.", "Reading the list of subscriptions."));
      $("filters").querySelectorAll("button").forEach((b) => put(b.lastElementChild, subs.length ? subs.filter((s) => matches(s, b.dataset.filter)).length : ""));
      [...$("key").children].forEach((item, i) => put(item.lastElementChild, subs.length ? count(subs.reduce((sum, s) => sum + (s.categories[i] || 0), 0)) : ""));
    }

    function commandFor(sub) {
      const identity = board.identity || {};
      const who = identity.object_id ? `--assignee-object-id ${identity.object_id}${identity.application ? " --assignee-principal-type ServicePrincipal" : ""}` : "--assignee \"<Core managed identity>\"";
      return `az role assignment create ${who} --role Reader --scope /subscriptions/${sub.id}`;
    }

    // The addresses that Core and the Console tested and cannot reach. The test runs apart from the
    // discovery, so it can name an address a few seconds later than the discovery fails.
    const failing = () => {
      const data = window.fdaiOutboundPaths?.state().data;
      const items = data ? data.items.filter((p) => p.state === "blocked" || p.state === "checking") : [];
      return { needed: items.filter((p) => NEEDED.includes(p.id)), others: items.filter((p) => !NEEDED.includes(p.id)) };
    };
    const allowed = (items) => [...new Set(items.map((p) => window.fdaiOutboundPaths.toAllow(p)))];

    function askPaths() {
      const paths = window.fdaiOutboundPaths;
      if (!paths || !board.problem || isDone() || Date.now() - askedPaths < PATHS_MS) return;
      if (!askedPaths) paths.onChange(() => { if (board && dialog.open) draw(); });
      askedPaths = Date.now();
      paths.refresh();
    }

    // Why Azure or the database could not be read, without the code of the program.
    function reasonWords(code) {
      const has = (...parts) => parts.some((part) => String(code || "").includes(part));
      if (has("identity_unavailable", "unauthorized")) return tUi("Azure에 로그인하지 못했습니다.", "FDAI could not sign in to Azure.");
      if (has("state_store")) return tUi("FDAI 데이터베이스에 저장하지 못했습니다.", "The FDAI database could not store the result.");
      if (has("throttled")) return tUi("Azure가 요청이 많다며 잠시 거절했습니다.", "Azure refused for a moment because of too many requests.");
      if (has("forbidden", "denied")) return tUi("Azure가 권한이 없다고 거절했습니다.", "Azure refused because a permission is missing.");
      if (has("timeout", "transport", "server_error")) return tUi("Azure에서 정상 응답을 받지 못했습니다.", "Azure gave no proper answer.");
      return tUi("Azure에서 읽지 못한 부분이 있습니다.", "Part of Azure could not be read.");
    }

    function problemWords(problem) {
      if (problem === "arm_no_subscriptions") return tUi("읽을 수 있는 구독이 아직 없습니다. FDAI 관리 ID에 읽기 권한(Reader)을 주면 자동으로 이어집니다. 방금 권한을 줬다면 적용까지 몇 분 걸릴 수 있습니다.", "No subscription can be read yet. Give FDAI's managed identity the Reader role and the discovery continues by itself. A role that was just given can take a few minutes to work.");
      const { needed } = failing();
      if (needed.length) {
        const hosts = allowed(needed).join(", ");
        return tUi(`탐색에 필요한 주소에 연결하지 못했습니다: ${hosts}. 연결되면 탐색이 저절로 이어집니다.`, `The discovery cannot reach the addresses it needs: ${hosts}. It continues by itself once they can be reached.`);
      }
      return `${reasonWords(problem)} ${tUi("자동으로 다시 시도합니다.", "It is tried again automatically.")}`;
    }

    // What the owner of the firewall has to open, in the place where the resources appear later.
    function blockedPanel() {
      const { needed, others } = board.problem && board.problem !== "arm_no_subscriptions" ? failing() : { needed: [] };
      if (!needed.length) return "";
      const paths = window.fdaiOutboundPaths;
      const list = (items) => `<ul>${items.map((p) => {
        const cause = paths.causeWords(p);
        const more = ["name_not_found", "foreign_certificate"].includes(p.cause) ? ` ${cause.fix}` : "";
        return `<li><b>${esc(paths.toAllow(p))}</b> <span>TCP ${esc(p.port)}</span><small>${esc(paths.words(p.name))} · ${esc(cause.seen)}${more ? `.${esc(more)}` : ""}</small></li>`;
      }).join("")}</ul>`;
      return `<div class="fdisc-deny fdisc-paths"><b>${esc(tUi("방화벽에서 열어야 할 주소", "Addresses to open in the firewall"))}</b>${list(needed)}
        ${others.length ? `<b>${esc(tUi("함께 여세요: 다른 기능에 필요한 주소", "Open these too: other functions need them"))}</b>${list(others)}` : ""}
        <button type="button" class="cs-btn" data-fdisc-copy>${esc(tUi("방화벽 요청 내용 복사", "Copy the firewall request"))}</button>
        <p>${esc(tUi("주소가 열리면 탐색이 저절로 이어집니다. 다시 설치할 필요가 없습니다.", "The discovery continues by itself once they are open. You need not install again."))}</p></div>`;
    }

    async function copyCommand(event) {
      const button = event.target.closest("[data-fdisc-copy]");
      if (!button) return;
      let copied = true;
      const command = $("groups").querySelector("code");
      const { needed, others } = failing();
      try { await navigator.clipboard.writeText(command ? command.textContent : window.fdaiOutboundPaths.requestText([...needed, ...others])); } catch (_e) { copied = false; }
      const text = copied ? tUi("복사했습니다", "Copied") : tUi("복사하지 못했습니다", "Could not copy");
      put(button, text);
      put($("say"), text);
    }

    function drawGroups(sub) {
      const area = $("groups");
      if (matches(sub, "denied")) {
        const mark = `denied ${sub.id} ${sub.status}`;
        if (area.dataset.mark === mark) return;
        area.dataset.mark = mark;
        const denied = sub.status === "denied";
        area.innerHTML = `<div class="fdisc-deny"><b>${esc(denied ? tUi("이 구독을 읽을 권한이 없습니다", "FDAI may not read this subscription") : tUi("이 구독을 불러오지 못했습니다", "This subscription could not be read"))}</b>
          <p>${esc(tUi("구독 ID", "Subscription ID"))} ${esc(sub.id)}${denied || !sub.reason ? "" : `<br>${esc(reasonWords(sub.reason))}`}</p>
          ${denied ? `<p>${esc(tUi("FDAI 관리 ID에 읽기 권한(Reader)을 주면 자동으로 이어서 탐색합니다. 다른 구독은 계속 진행합니다.", "Give FDAI's managed identity the Reader role and the discovery continues by itself. The other subscriptions go on."))}</p><code>${esc(commandFor(sub))}</code><button type="button" class="cs-btn" data-fdisc-copy>${esc(tUi("명령 복사", "Copy command"))}</button>`
            : `<p>${esc(tUi("자동으로 다시 시도합니다.", "It is tried again automatically."))}</p>`}</div>`;
        return;
      }
      if (!detail || !detail.groups.length) {
        const text = sub.status === "waiting" ? tUi("순서를 기다리고 있습니다.", "Waiting for its turn.")
          : sub.status === "done" && !sub.groups ? tUi("리소스 그룹이 없습니다.", "It has no resource groups.") : tUi("리소스 그룹을 읽고 있습니다.", "Reading the resource groups.");
        area.dataset.mark = "";
        area.innerHTML = `<p class="fdisc-none">${esc(text)}</p>`;
        return;
      }
      const mark = [detail.id, detail.reading, detail.run, detail.items.length, sub.status, detail.groups.map((g) => `${g.found}/${g.expected}`).join()].join("|");
      if (area.dataset.mark === mark) return;
      const before = detail.drawn === `${detail.id} ${detail.reading}` ? detail.shownItems : detail.items.length;
      area.dataset.mark = mark;
      detail.drawn = `${detail.id} ${detail.reading}`;
      const lists = detail.groups.map(() => []);
      detail.items.forEach((item, i) => lists[item[0]] && lists[item[0]].push([item, i >= before]));
      const settled = sub.status === "done";
      const order = detail.groups.map((_, i) => i).sort((a, b) => {
        const size = (g) => Math.max(g.expected || 0, g.found);
        return size(detail.groups[b]) - size(detail.groups[a]) || a - b;
      });
      detail.squares = new Map();
      // fdai-ignore: fdai.js.inner-html reason=names and types are escaped; the rest are numbers from this file
      area.innerHTML = order.map((index) => {
        const group = detail.groups[index];
        const list = settled ? lists[index].slice().sort((a, b) => a[0][1] - b[0][1] || String(a[0][2]).localeCompare(b[0][2])) : lists[index];
        const size = Math.max(group.expected || 0, group.found);
        const each = Math.max(1, Math.ceil(size / SQUARES));
        detail.squares.set(String(index), { list, each });
        const types = new Map();
        list.forEach(([item]) => types.set(item[2], (types.get(item[2]) || 0) + 1));
        const top = [...types].sort((a, b) => b[1] - a[1]);
        const more = top.length > 3 ? tUi(` 외 ${top.length - 3}종`, ` and ${top.length - 3} more`) : "";
        const squares = Array.from({ length: Math.ceil(size / each) }, (_, i) => {
          const entry = list[i * each];
          return entry ? `<i style="background:${colour(entry[0][1])}"${entry[1] ? " class=\"is-new\"" : ""}></i>` : i * each < group.found ? "<i class=\"is-found\"></i>" : "<i></i>";
        }).join("");
        const facts = `${group.expected == null || settled ? things(group.found, "개", "resource", "resources") : `${count(group.found)} / ${things(group.expected, "개", "resource", "resources")}`}${each > 1 ? tUi(` · 한 칸 ${each}개`, ` · ${each} per square`) : ""}`;
        const summary = top.length ? top.slice(0, 3).map(([type, n]) => `${typeName(type)} ${count(n)}`).join(" · ") + more
          : settled ? tUi("리소스가 없습니다", "No resources") : tUi("아직 찾은 리소스가 없습니다", "No resource found yet");
        return `<div class="fdisc-group" data-group="${index}"><header>${ends(group.name)}<em>${esc(facts)}</em></header><div>${squares}</div><p title="${esc(summary)}">${esc(summary)}</p></div>`;
      }).join("");
      detail.shownItems = detail.items.length;
    }

    function drawFeed(sub) {
      const links = detail ? Object.entries(detail.links).sort((a, b) => b[1] - a[1]).slice(0, 4) : [];
      const early = ["checking", "resources"].includes(board.stage);
      let title = tUi("방금 찾은 리소스", "Just found");
      let html = "";
      if (matches(sub, "denied")) {
        title = tUi("이 구독에서 찾은 리소스", "Resources found here");
        html = `<li class="is-text">${esc(tUi("아직 읽지 못해 개수를 알 수 없습니다.", "Not read yet, so the number is unknown."))}</li>`;
      } else if (links.length) {
        title = tUi("이 구독에서 찾은 관계", "Relations found here");
        html = links.map(([type, n]) => `<li class="is-link"><span>${esc(LINKS[type] ? say(LINKS[type]) : type)}</span><u><i style="width:${n / links[0][1] * 100}%"></i></u><em>${count(n)}</em></li>`).join("");
      } else {
        const last = detail ? detail.items.slice(-4).reverse() : [];
        html = last.map((item) => `<li><i style="background:${colour(item[1])}"></i>${ends(item[3])}<span>${esc(typeName(item[2]))}</span></li>`).join("");
        if (!last.length) html = `<li class="is-text">${esc(early ? tUi("찾는 대로 여기에 보입니다.", "They appear here as they are found.") : tUi("찾은 리소스가 없습니다.", "No resources found."))}</li>`;
        else if (!early) title = tUi("이 구독에서 찾은 리소스", "Resources found here");
      }
      const key = title + html;
      if (key === feedKey) return;
      feedKey = key;
      put($("feedTitle"), title);
      $("feed").innerHTML = html;
    }

    function drawOne() {
      const sub = board.subscriptions.find((s) => s.id === selected);
      $("follow").hidden = !["checking", "resources"].includes(board.stage);
      $("follow").setAttribute("aria-pressed", String(following));
      if (!sub) {
        const panel = blockedPanel();
        $("follow").hidden = $("follow").hidden || Boolean(panel);
        $("feed").parentNode.hidden = Boolean(panel);
        put($("name"), panel ? tUi("Azure에 연결하지 못함", "Azure cannot be reached") : tUi("구독 확인 중", "Checking subscriptions"));
        put($("facts"), panel ? tUi("자동으로 다시 확인하고 있습니다", "It is checked again automatically") : tUi("읽을 수 있는 구독을 찾고 있습니다", "Looking for subscriptions that can be read"));
        // The same panel stays in place, so that a selected address or the button keeps its state.
        if ($("groups").dataset.mark !== panel) {
          $("groups").dataset.mark = panel;
          $("groups").innerHTML = panel;
        }
        return;
      }
      $("feed").parentNode.hidden = false;
      const heading = $("name");
      if (heading.dataset.name !== nameOf(sub)) {
        heading.dataset.name = nameOf(sub);
        heading.innerHTML = ends(nameOf(sub));
      }
      const groups = sub.groups ? tUi(` · 리소스 그룹 ${sub.groups}개`, ` · ${sub.groups} resource group${sub.groups === 1 ? "" : "s"}`) : "";
      const total = things(sub.status === "done" || sub.expected == null ? sub.found : sub.expected, "개", "resource", "resources");
      put($("facts"), matches(sub, "denied") || sub.status === "waiting" ? say(STATUSES[sub.status])
        : (isEnglish() ? "" : "리소스 ") + (sub.status === "done" || sub.expected == null ? total : `${count(sub.found)} / ${total}`) + groups);
      drawGroups(sub);
      drawFeed(sub);
    }

    function drawClock() {
      if (!board || !board.started_ms) return;
      const percent = isDone() ? 100 : Math.min(99, Math.floor((board.share || 0) * 100));
      const left = timeLeft();
      const readable = board.subscriptions.filter((s) => s.status === "done").length;
      const found = board.subscriptions.reduce((sum, s) => sum + s.found, 0);
      if (dialog.open) {
        put($("percent"), percent);
        put($("left"), left);
        put($("elapsed"), isDone() ? tUi(`${duration(elapsedMs())} 걸렸습니다`, `Took ${duration(elapsedMs())}`) : tUi(`${duration(elapsedMs())} 지남`, `${duration(elapsedMs())} so far`));
      }
      dock.querySelector("circle + circle").setAttribute("stroke-dasharray", `${percent} 100`);
      put(dock.querySelector("b"), isDone() ? tUi("첫 탐색 완료", "First discovery done") : tUi(`첫 탐색 ${percent}%`, `First discovery ${percent}%`));
      put(dock.querySelector("small"), isDone() ? things(found, "개 리소스", "resource", "resources")
        : board.subscriptions.length ? `${tUi("구독", "Subscriptions")} ${readable} / ${board.subscriptions.length} · ${left}` : left);
    }

    function draw() {
      if (!dialog.open) {
        drawClock();
        return;
      }
      const subs = board.subscriptions;
      const done = isDone();
      const found = subs.reduce((sum, s) => sum + s.found, 0);
      const missing = subs.filter((s) => matches(s, "denied")).length;
      put($("title"), done ? tUi("첫 리소스 탐색 완료", "First resource discovery done") : tUi("첫 리소스 탐색", "First resource discovery"));
      put($("lead"), (subs.length ? `${tUi(`구독 ${subs.length}개`, `${subs.length} subscription${subs.length === 1 ? "" : "s"}`)} · ` : "") + tUi("읽기만 하며 설정을 바꾸지 않습니다", "It only reads and changes no settings"));
      put($("small"), done ? tUi("닫기", "Close") : tUi("작게 보기", "Minimize"));
      put($("go"), done ? tUi("대시보드 열기", "Open the dashboard") : tUi("대시보드 먼저 보기", "See the dashboard first"));
      $("go").classList.toggle("is-main", done);
      $("setup").hidden = !done;
      $("past").hidden = !done;
      const problem = done ? "" : board.problem;
      $("problem").hidden = !problem;
      put($("problem"), problem ? problemWords(problem) : "");
      askPaths();
      const left = missing ? tUi(` 읽지 못한 구독 ${missing}개는 빠져 있습니다.`, ` ${missing} subscription${missing === 1 ? " that" : "s that"} could not be read ${missing === 1 ? "is" : "are"} left out.`) : "";
      put($("note"), done ? tUi(`리소스 ${count(found)}개와 관계 ${count(board.relations.found)}개를 찾았습니다. 대시보드는 리소스 그룹도 함께 세어 더 많습니다.${left}`, `Found ${things(found, "", "resource", "resources")} and ${things(board.relations.found, "", "relation", "relations")}. The dashboard also counts resource groups, so its total is higher.${left}`)
        : (subs.length ? tUi("오른쪽 사각형 하나가 리소스 하나입니다. ", "Each square is one resource. ") : "") + tUi("창을 닫아도 탐색은 계속됩니다.", "The discovery goes on when you close this window."));
      const news = `${board.stage}${problem ? $("problem").textContent : ""}`;
      if (announced !== news) {
        announced = news;
        put($("say"), problem ? $("problem").textContent : done ? $("note").textContent : dialog.querySelector(".is-on b") ? $("title").textContent : "");
      }
      follow();
      drawSteps();
      drawRows();
      drawOne();
      drawClock();
    }

    function showTip(event) {
      const tip = $("tip");
      const square = event.target.closest(".fdisc-group > div > i");
      const group = square && detail && detail.squares && detail.squares.get(square.closest(".fdisc-group").dataset.group);
      const entry = group && group.list[[...square.parentNode.children].indexOf(square) * group.each];
      tip.hidden = !entry;
      if (!entry) return;
      const [, , type, name, location] = entry[0];
      put(tip, [name, typeName(type), location].filter(Boolean).join(" · "));
      const box = dialog.getBoundingClientRect();
      tip.style.left = `${Math.max(8, Math.min(box.width - tip.offsetWidth - 8, event.clientX - box.left + 12))}px`;
      tip.style.top = `${Math.max(8, event.clientY - box.top - tip.offsetHeight - 10)}px`;
    }

    function open() {
      memory(sessionStorage, SMALL, "");
      dock.hidden = true;
      if (!dialog.open) dialog.showModal();
      draw();
      loadDetail();
    }

    // Leaving keeps the discovery in the corner while it runs. A result that was seen stays closed.
    function leave() {
      if (dialog.open) dialog.close();
      if (isDone()) {
        memory(localStorage, SEEN, String(board.id));
        dock.hidden = true;
        stop();
        return;
      }
      memory(sessionStorage, SMALL, "1");
      dock.hidden = false;
      drawClock();
      dock.focus();
    }

    function stop() {
      window.clearTimeout(timer);
      window.clearInterval(clock);
      timer = 0;
      clock = 0;
    }

    function mount() {
      dialog = document.createElement("dialog");
      dialog.className = "fdisc";
      dialog.setAttribute("aria-labelledby", "fdiscTitle");
      dialog.setAttribute("data-i18n-skip", "");
      dialog.addEventListener("cancel", (event) => {
        event.preventDefault();
        leave();
      });
      dock = document.createElement("button");
      dock.type = "button";
      dock.className = "fdisc-dock";
      dock.hidden = true;
      dock.setAttribute("data-i18n-skip", "");
      dock.innerHTML = `<svg viewBox="0 0 44 44" aria-hidden="true"><circle cx="22" cy="22" r="18"/><circle cx="22" cy="22" r="18" pathLength="100" stroke-dasharray="0 100"/></svg><span><b></b><small></small></span>`;
      dock.addEventListener("click", open);
      document.body.append(dialog, dock);
      build();
      clock = window.setInterval(drawClock, 1000);
      window.addEventListener("fdai:locale-change", () => {
        if (!board || !board.subscriptions) return;
        build();
        draw();
      });
    }

    // Core may still be starting. The wait grows, so that a Core that stays away costs little.
    function askLater() {
      const wait = later;
      later = Math.min(RARELY_MS, later * 2);
      return wait;
    }

    function receive(next) {
      if (next.state !== "running" && next.state !== "complete") {
        // Core started again after the discovery, so there is nothing more to follow.
        if (board && next.state === "none") {
          if (dialog.open) dialog.close();
          dock.hidden = true;
          stop();
        }
        if (next.state === "none") memory(sessionStorage, NONE, "1");
        return next.state === "none" ? 0 : askLater();
      }
      if (next.state === "complete" && memory(localStorage, SEEN) === String(next.id)) return 0;
      const first = !board;
      later = AGAIN_MS;
      if (board && board.id !== next.id) {
        selected = "";
        detail = null;
        pace = { share: -1, elapsed: 0 };
      }
      board = next;
      ageMs = Date.now() - next.now_ms;
      if (pace.share !== next.share) pace = { share: next.share, elapsed: elapsedMs() };
      if (first) {
        mount();
        if (memory(sessionStorage, SMALL)) {
          dock.hidden = false;
          drawClock();
        } else open();
      } else draw();
      if (dialog.open) loadDetail();
      return next.state === "complete" ? 0 : document.hidden ? 5000 : 1000;
    }

    async function poll() {
      let wait = 0;
      try {
        const response = await fetch(URL_BOARD, { cache: "reload" });
        if (response.ok) wait = receive(await response.json());
        else if (response.status === 401 || response.status === 403 || response.status === 404) wait = 0;
        else wait = askLater();
      } catch (_e) { wait = askLater(); }
      if (wait) timer = window.setTimeout(poll, wait);
    }
    poll();
  }
