// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

  // <fdai-parts>
  // Shared parts for Console Web screens (window.FdaiParts). Every function returns a DOM node.
  // Pass text that is already in the reader's language: FdaiParts.tx(ko, en).
  // This script is deferred: a screen reads window.FdaiParts from DOMContentLoaded on, never while it is parsed.
  // Styles: assets/css/fdai-console-parts.css. Samples: /labs/components-overview.
  const FdaiParts = (() => {
    const isEn = () => (document.documentElement.lang || "").toLowerCase().startsWith("en");
    // An empty English text means "leave it out", for example a Korean counting unit.
    const tx = (ko, en) => (en === "" && isEn() ? "" : tUi(ko, en));
    const LIST_PAGE = 20;
    const FACTS_SHOWN = 6;

    function el(tag, cls, ...kids) {
      const node = document.createElement(tag);
      if (cls) node.className = cls;
      node.append(...kids.filter((k) => k !== null && k !== undefined && k !== ""));
      return node;
    }

    // Text for a reader, or "" when there is nothing readable to show.
    function clean(value) {
      if (value === null || value === undefined || typeof value === "object") return "";
      return detailIsEmpty(value) ? "" : detailProse(value);
    }

    // Console paths and https links only. Anything else gives "" and the part is drawn without a link.
    function safeHref(raw) {
      const s = String(raw ?? "").trim();
      if (!s) return "";
      try {
        const u = new URL(s, location.origin);
        if (u.origin === location.origin && /^[/#?]/.test(s) && !/^\/[/\\]/.test(s)) return s;
        return u.protocol === "https:" ? u.href : "";
      } catch (_e) {
        return "";
      }
    }

    function setLink(node, href) {
      node.href = href;
      if (/^https:/.test(href) && new URL(href).origin !== location.origin) {
        node.target = "_blank";
        node.rel = "noopener noreferrer";
      }
      return node;
    }

    function link(label, href, cls = "fp-link") {
      const safe = safeHref(href);
      return safe ? setLink(el("a", cls, clean(label)), safe) : null;
    }

    /* Badge. tone: critical | sec | sre | live | human | neutral */
    function badge(text, tone) {
      const label = clean(text);
      return label ? el("span", `fp-badge tone-${tone || "neutral"}`, label) : null;
    }

    const SEVERITY = {
      critical: ["critical", "긴급", "Critical"],
      high: ["sre", "높음", "High"],
      medium: ["neutral", "보통", "Medium"],
      low: ["neutral", "낮음", "Low"],
    };
    function severity(level) {
      const hit = SEVERITY[String(level ?? "").trim().toLowerCase()];
      return hit ? badge(tx(hit[1], hit[2]), hit[0]) : badge(tx("등급 없음", "Not rated"), "neutral");
    }

    // While the work runs the button shows it and ignores further presses.
    async function runBusy(btn, work) {
      if (btn.getAttribute("aria-busy") === "true") return;
      btn.setAttribute("aria-busy", "true");
      try {
        await work();
      } catch (err) {
        if (!err || err.name !== "AbortError") showToast(clean(err && err.userMessage) || tx("처리하지 못했습니다. 다시 시도해 주세요.", "That did not work. Please try again."));
      } finally {
        btn.removeAttribute("aria-busy");
      }
    }

    /* Button. kind: main (one per area) | normal | quiet | danger */
    function button({ label, kind = "normal", href, onClick, disabled = false, hint = "" }) {
      const safe = href ? safeHref(href) : "";
      const cls = { main: " cs-btn-accent", quiet: " is-quiet", danger: " is-danger" }[kind] || "";
      const node = el(safe ? "a" : "button", `cs-btn${cls}`, clean(label));
      node.setAttribute("data-action-surface", "none");
      if (hint) node.title = hint;
      if (safe) return setLink(node, safe);
      node.type = "button";
      node.disabled = disabled === true || typeof onClick !== "function";
      if (typeof onClick === "function") node.addEventListener("click", (ev) => runBusy(node, () => onClick(ev)));
      return node;
    }

    function state(kind, { title, text, onRetry } = {}) {
      const known = {
        empty: [tx("표시할 항목이 없습니다", "Nothing to show"), ""],
        unavailable: [tx("아직 측정되지 않았습니다", "Not measured yet"), ""],
        error: [tx("불러오지 못했습니다", "Could not load this"), tx("잠시 후 다시 시도해 주세요.", "Please try again in a moment.")],
      }[kind] || ["", ""];
      // A reason why it could not be read is a failure, whatever the caller calls it.
      const failed = kind === "unavailable" && /못했습니다|않았습니다\. 잠시|연결할 수 없|멈췄습니다|could not|did not answer|cannot be reached|too long/i.test(clean(text));
      const box = el("div", `fp-state is-${kind}`, el("strong", "", clean(title) || (failed ? tx("불러오지 못했습니다", "Could not load this") : known[0])));
      const more = clean(text) || known[1];
      if (more) box.append(el("p", "", more));
      if (typeof onRetry === "function") box.append(button({ label: tx("다시 시도", "Try again"), onClick: onRetry }));
      box.setAttribute("role", kind === "error" ? "alert" : "status");
      return box;
    }

    function loading(rows = 3, label) {
      const box = el("div", "fp-loading");
      box.setAttribute("role", "status");
      box.setAttribute("aria-busy", "true");
      box.setAttribute("aria-label", clean(label) || tx("불러오는 중", "Loading"));
      for (let i = 0; i < rows; i += 1) box.append(el("span", "", el("i", "cs-skeleton"), el("i", "cs-skeleton")));
      return box;
    }

    // Says why a request failed in words a reader can act on. Codes stay out of the text.
    function failure(err, onRetry) {
      const status = Number(err && err.status) || 0;
      if (status === 401) return state("error", { text: tx("로그인이 끝났습니다. 다시 로그인해 주세요.", "Your sign-in has ended. Please sign in again."), onRetry });
      if (status === 403) return state("error", { text: tx("이 내용을 볼 권한이 없습니다.", "You do not have access to this."), onRetry });
      if (status === 404) return state("error", { title: tx("기록을 찾지 못했습니다", "Record not found"), text: tx("삭제되었거나 더 이상 보관하지 않는 항목입니다.", "It was deleted or is no longer kept."), onRetry });
      return state("error", { onRetry });
    }

    async function fetchJson(url, { signal } = {}) {
      const res = await fetch(url, { signal, headers: { accept: "application/json" } });
      if (!res.ok) throw Object.assign(new Error(`HTTP ${res.status}`), { status: res.status });
      return res.json();
    }

    // Where the resource screen opens this Azure resource, or "" when the reference is not one.
    function resourceHref(ref) {
      const id = String(ref ?? "").trim();
      return /^(\/subscriptions\/|scope-[0-9a-f]+\/).*\/providers\/[^/]+\/[^/]+\/[^/]+/i.test(id) ? `/overview/resources?item=${encodeURIComponent(id)}` : "";
    }

    /* Icons for the places a reader looks for first: the subscription, the resource group and the kind
       of a resource. "" when nothing certain is known, so that no icon says something wrong. */
    const placeIcon = (() => {
      const SUB = "/azure-icons/subscriptions.svg";
      const GROUP = "/azure-icons/resource-groups.svg";
      const known = (type, name = "") => {
        const src = typeof window.fdaiResolveAzureIcon === "function" ? safeHref(window.fdaiResolveAzureIcon(type, name)) : "";
        return src && !src.endsWith("/resource-graph.svg") ? src : "";
      };
      const named = (value) => known(value) || known(value.toLowerCase().replace(/\s+/g, "-"));
      const LABELS = [
        [/^((azure |대상 )?구독( 이름)?|(azure )?subscriptions?( name)?)$/i, () => SUB],
        [/^((대상 )?리소스 그룹|resource groups?)$/i, () => GROUP],
        [/^(리소스 (종류|유형)|resource (type|kind))$/i, named],
        [/^((대상 )?리소스( 이름)?|(target )?resource( name)?)$/i, (value) => known("", value)],
        [/^(가상 네트워크|서브넷|스토리지 계정|키 볼트|공용 ip( 주소)?|네트워크 보안 그룹|virtual network|subnet|storage account|key vault|public ip( address)?|network security group)$/i, (_value, label) => named(label)],
      ];
      return {
        SUB,
        GROUP,
        // A number says how many there are and names none of them.
        ofFact(label, value) {
          const [k, v] = [clean(label), clean(value)];
          if (!v || /^[\d.,]+\s*(개|건|곳)?$/.test(v) || /^(기록 없음|없음|no record|none)/i.test(v)) return "";
          return LABELS.find(([test]) => test.test(k))?.[1](v, k) || "";
        },
        ofRef(ref) {
          const id = String(ref ?? "").trim();
          const product = productIcons.icon(productIcons.of(id));
          if (product) return product;
          const type = productIcons.typeOfId(id);
          if (type) return known(type);
          if (/\/resource-?groups?\/[^/]+$/i.test(id)) return GROUP;
          return "";
        },
      };
    })();

    // The value of a line in a detail panel, with an icon when the line names a place.
    function factValue(label, value) {
      const box = el("strong", "ov-dr-stat-val");
      const src = placeIcon.ofFact(label, value);
      if (src) {
        const img = el("img", "fp-fact-icon");
        img.src = src;
        img.alt = "";
        box.append(img);
      }
      box.append(value);
      return box;
    }

    /* Where an item is. A record holds a subscription as its ID, or as the scope hash in front of a
       stored resource ID. The reader gets the name; the ID stays in the references. */
    const where = (() => {
      const KEPT = "fdai-subscription-names", KEPT_PRODUCTS = "fdai-image-products";
      const names = new Map(); // ID or scope hash -> { id, name }
      let asked = null;
      let ready = false;

      const learn = (rows) => (Array.isArray(rows) ? rows : []).forEach((s) => [s?.id, s?.scope].forEach((key) => { if (key) names.set(String(key).toLowerCase(), s); }));
      try { learn(JSON.parse(sessionStorage.getItem(KEPT) || "[]")); productIcons.learn(JSON.parse(sessionStorage.getItem(KEPT_PRODUCTS) || "[]")); } catch (_e) { /* The names are read again below. */ }

      function load() {
        asked ||= fetchJson("/api/v1/overview/subscriptions").then((got) => {
          if (got?.measurement_status !== "measured") throw new Error("not measured");
          learn(got.subscriptions);
          productIcons.learn(got.products);
          ready = true;
          try { sessionStorage.setItem(KEPT, JSON.stringify(got.subscriptions)); sessionStorage.setItem(KEPT_PRODUCTS, JSON.stringify(got.products || [])); } catch (_e) { /* Only costs one more read. */ }
        }).catch(() => { asked = null; });
        return asked;
      }

      function keyOf(ref) {
        const s = String(ref ?? "").trim().toLowerCase();
        const guid = "[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}";
        const hit = s.match(new RegExp(`(?:^|/)subscriptions/(${guid})(?:/|$)`)) || s.match(/^(scope-[0-9a-f]{16})(?:\/|$)/) || s.match(new RegExp(`^(${guid})$`));
        return hit ? hit[1] : "";
      }

      const nameOf = (ref) => clean(names.get(keyOf(ref))?.name);
      const idOf = (ref) => { const key = keyOf(ref); return names.get(key)?.id || (/^scope-/.test(key) ? "" : key); };
      const groupOf = (ref) => { const g = String(ref ?? "").match(/\/resource-?groups?\/([^/]+)/i); return g ? g[1] : ""; };

      // Never empty for a reference that names a subscription, also when its name is not known.
      function subscription(ref) {
        if (!keyOf(ref)) return "";
        const id = idOf(ref);
        return nameOf(ref) || (id ? tx(`이름 확인 안 됨 (ID ${id.slice(0, 8)}…)`, `Name not known (ID ${id.slice(0, 8)}…)`) : tx("이름 확인 안 됨", "Name not known"));
      }

      // One entry per subscription of these references, the largest first. "" stands for unknown.
      function spread(refs) {
        const found = new Map();
        refs.forEach((ref) => {
          const key = nameOf(ref) || idOf(ref) || keyOf(ref);
          const seen = found.get(key) || { ref: key ? ref : "", count: 0 };
          seen.count += 1;
          found.set(key, seen);
        });
        return Array.from(found.values()).sort((a, b) => Boolean(b.ref) - Boolean(a.ref) || b.count - a.count);
      }

      const isSubscription = (ref) => Boolean(keyOf(ref)) && !groupOf(ref) && !/\/providers\//i.test(ref);

      // "rg-app · Payments production", for the second line of a list item.
      const line = (ref) => [groupOf(ref), subscription(ref)].filter(Boolean).join(" · ");

      // Name of a reference that is a whole subscription. Without a name the reader still learns what it is.
      const wholeName = (ref) => nameOf(ref) || (idOf(ref) ? tx(`Azure 구독 ${idOf(ref).slice(0, 8)}…`, `Azure subscription ${idOf(ref).slice(0, 8)}…`) : tx("Azure 구독 (이름 확인 안 됨)", "Azure subscription (name not known)"));

      // The subscription and the resource group as lines under the item called `name`, or null.
      function grid(ref, name) {
        if (!keyOf(ref) || isSubscription(ref)) return null;
        const group = groupOf(ref);
        const rows = [[tx("구독", "Subscription"), subscription(ref)], [tx("리소스 그룹", "Resource group"), group.toLowerCase() === clean(name).toLowerCase() ? "" : group]].filter(([, v]) => v);
        return el("div", "ov-dr-stat-grid is-rows fp-place", ...rows.map(([k, v]) => {
          const value = factValue(k, v);
          value.setAttribute("data-fact-value", "");
          return el("div", "ov-dr-stat", el("span", "ov-dr-stat-label", k), value);
        }));
      }
      return { load, keyOf, nameOf, idOf, groupOf, subscription, spread, isSubscription, line, wholeName, grid, isReady: () => ready };
    })();
    window.fdaiSubscriptionName = where.nameOf;
    // Resolves when the names are known, or when they could not be read.
    window.fdaiSubscriptionsRead = where.load;
    if (document.querySelector(".panel-view")) where.load();

    /* Address in the Azure portal: portal(ref, "overview" | "users"). "users" is "Access control (IAM)". ref is a
       resource ID, a stored resource ID or a management group. "" when the subscription is not known. */
    function portal(ref, page = "overview", tenant = "") {
      const at = `https://portal.azure.com/#@${/^[\w.-]+$/.test(tenant) ? tenant : ""}/resource`, id = String(ref ?? "").trim();
      if (/^\/providers\/Microsoft\.Management\/managementGroups\/[\w.()-]+$/i.test(id)) return `${at}${id}/${page}`;
      const sub = where.idOf(id);
      if (!sub) return "";
      const rest = id.replace(/^(\/subscriptions\/[^/]+|scope-[^/]+)/i, "").replace(/^\/resource-groups?\//i, "/resourceGroups/");
      // A part of a resource, such as one secret, has no page of its own.
      return `${at}/subscriptions/${sub}${rest.replace(/(\/providers\/[^/]+\/[^/]+\/[^/]+)\/.+$/i, "$1")}/${page}`;
    }

    /* Name of an Azure region as people know it: region("koreacentral"). An unknown code stays as it is. */
    const REGIONS = {
      koreacentral: ["한국 중부", "Korea Central"], koreasouth: ["한국 남부", "Korea South"], japaneast: ["일본 동부", "Japan East"], japanwest: ["일본 서부", "Japan West"],
      eastus: ["미국 동부", "East US"], eastus2: ["미국 동부 2", "East US 2"], westus: ["미국 서부", "West US"], westus2: ["미국 서부 2", "West US 2"], westus3: ["미국 서부 3", "West US 3"],
      centralus: ["미국 중부", "Central US"], northcentralus: ["미국 중북부", "North Central US"], southcentralus: ["미국 중남부", "South Central US"], westcentralus: ["미국 중서부", "West Central US"],
      canadacentral: ["캐나다 중부", "Canada Central"], canadaeast: ["캐나다 동부", "Canada East"], brazilsouth: ["브라질 남부", "Brazil South"],
      northeurope: ["북유럽", "North Europe"], westeurope: ["서유럽", "West Europe"], uksouth: ["영국 남부", "UK South"], ukwest: ["영국 서부", "UK West"], francecentral: ["프랑스 중부", "France Central"],
      germanywestcentral: ["독일 중서부", "Germany West Central"], swedencentral: ["스웨덴 중부", "Sweden Central"], norwayeast: ["노르웨이 동부", "Norway East"], switzerlandnorth: ["스위스 북부", "Switzerland North"],
      italynorth: ["이탈리아 북부", "Italy North"], polandcentral: ["폴란드 중부", "Poland Central"], spaincentral: ["스페인 중부", "Spain Central"],
      southeastasia: ["동남아시아", "Southeast Asia"], eastasia: ["동아시아", "East Asia"], australiaeast: ["호주 동부", "Australia East"], australiasoutheast: ["호주 남동부", "Australia Southeast"],
      centralindia: ["인도 중부", "Central India"], southindia: ["인도 남부", "South India"], uaenorth: ["아랍에미리트 북부", "UAE North"], southafricanorth: ["남아프리카 북부", "South Africa North"],
      global: ["지역 구분 없음", "Global"],
    };
    const region = (code) => { const key = String(code ?? "").toLowerCase().replace(/\s+/g, ""); return Object.hasOwn(REGIONS, key) ? tx(...REGIONS[key]) : clean(code); };

    /* Resource name with its icon: resource({ name, type, icon, ref }) */
    function resource({ name, type, icon, ref }) {
      const src = safeHref(icon) || (typeof window.fdaiResolveAzureIcon === "function" ? safeHref(window.fdaiResolveAzureIcon(type || "", name || "", ref || "")) : "");
      const box = el("span", "fp-res");
      if (src) {
        const img = el("img");
        img.src = src;
        img.alt = "";
        box.append(img);
      }
      box.append(el("span", "", clean(name) || tx("이름 없음", "Unnamed")));
      return box;
    }

    /* List row: row({ badge, title, sub, end, href | onOpen }). badge is a node or null, end a text or a node. */
    function row({ badge: mark = null, title, sub, end, href, onOpen }) {
      const safe = safeHref(href);
      const opens = typeof onOpen === "function";
      const node = el(opens ? "button" : safe ? "a" : "div", `fp-row${mark ? "" : " is-plain"}`);
      if (mark) node.append(el("span", "fp-row-badge", mark));
      const text = el("span", "fp-row-text", el("strong", "", title instanceof Node ? title : clean(title) || tx("이름 없음", "Unnamed")));
      if (clean(sub)) text.append(el("small", "", clean(sub)));
      node.append(text, el("span", "fp-row-end", end instanceof Node ? end : clean(end)));
      if (opens || safe) {
        const chev = el("i", "fp-chev");
        chev.setAttribute("aria-hidden", "true");
        node.append(chev);
      }
      if (opens) {
        node.type = "button";
        node.addEventListener("click", () => onOpen(node));
      } else if (safe) setLink(node, safe);
      return node;
    }

    /* List: list(rows, { empty, page }). rows are row() options. Long lists grow page by page. */
    function list(rows, { empty, page = LIST_PAGE } = {}) {
      const all = Array.isArray(rows) ? rows : [];
      if (!all.length) return state("empty", { title: empty });
      const ul = el("ul", "fp-list");
      const box = el("div", "", ul);
      let shown = 0;
      const more = el("button", "fp-more");
      more.type = "button";
      const grow = () => {
        const next = all.slice(shown, shown + page).map((r) => el("li", "", row(r)));
        ul.append(...next);
        shown += next.length;
        const left = all.length - shown;
        if (left <= 0) more.remove();
        else more.textContent = tx(`${Math.min(page, left)}건 더 보기 (남은 ${left.toLocaleString()}건)`, `Show ${Math.min(page, left)} more (${left.toLocaleString()} left)`);
        return next[0];
      };
      grow();
      if (shown < all.length) {
        more.addEventListener("click", () => grow()?.querySelector("a, button")?.focus());
        box.append(more);
      }
      return box;
    }

    /* Card: card({ title, count, link: { label, href }, body }). body is one node or a list of nodes. */
    function card({ title, count, link: more, body = [] }) {
      const heading = el("h3", "", clean(title));
      const head = el("div", "fp-card-head", heading);
      if (clean(count)) head.append(el("span", "fp-count", clean(count)));
      const a = more ? link(more.label, more.href) : null;
      if (a) head.append(a);
      const node = el("section", "fp-card", head, ...[].concat(body));
      node.setAttribute("data-parts", "");
      node.setAttribute("aria-label", heading.textContent);
      return node;
    }

    /* Figure card: figure({ label, value, unit, note, alert, href | onOpen }). No value is never shown as 0. */
    function figure({ label, value, unit, note, alert = false, href, onOpen }) {
      const safe = safeHref(href);
      const opens = typeof onOpen === "function";
      const node = el(opens ? "button" : safe ? "a" : "div", `fp-figure${alert ? " is-alert" : ""}`, el("span", "fp-figure-label", clean(label)));
      const number = typeof value === "number" ? (Number.isFinite(value) ? value.toLocaleString() : "") : clean(value);
      const val = el("strong", `fp-figure-value${number ? "" : " is-unmeasured"}`, number === "…" ? "" : number || tx("미측정", "Not measured"));
      if (number === "…") { const wait = el("span", "", tx("불러오는 중", "Loading")); wait.dataset.wait = ""; val.append(wait); }
      if (number && number !== "…" && clean(unit)) val.append(el("small", "", clean(unit)));
      node.append(val);
      if (clean(note)) node.append(el("span", "fp-figure-note", clean(note)));
      if (opens) {
        node.type = "button";
        node.addEventListener("click", () => onOpen(node));
      } else if (safe) setLink(node, safe);
      return node;
    }
    const figures = (items) => el("div", "fp-figures", ...items.map(figure));

    /* Filter chips: chips({ label, items: [{ key, label, count }], active, onChange }) */
    function chips({ label, items, active, onChange }) {
      const box = el("div", "fp-chips");
      box.setAttribute("role", "group");
      box.setAttribute("aria-label", clean(label));
      items.forEach((item) => {
        const chip = el("button", "fp-chip", clean(item.label));
        if (Number.isFinite(item.count)) chip.append(el("span", "", item.count.toLocaleString()));
        chip.type = "button";
        chip.setAttribute("aria-pressed", String(item.key === active));
        chip.addEventListener("click", () => {
          box.querySelectorAll(".fp-chip").forEach((c) => c.setAttribute("aria-pressed", String(c === chip)));
          onChange(item.key);
        });
        box.append(chip);
      });
      return box;
    }

    /* Detail drawer. One reading order for every screen:
         summary, the one target, what to do, content, steps so far, related screens, references (closed).
       What to do comes before the content, and before a list of several targets, so a long list never hides it.
       Its first link is the button of the step. Beside "nothing to do" and beside a decision at the bottom
       no link is a button: they all lead to related screens. Mark a first link that does not do the
       step, such as the raw record, with side: true, so it never becomes the button.
       drawer.open({
         id, title, badge: { text, tone }, meta, summary,
         targets: [{ name, type, icon, sub, href, ref }],   ref: the Azure resource ID. It opens the resource screen
                                                            and shows the subscription and the resource group by itself.
         where: [ref, …]   the resource of every item, for a panel about many items: lists their subscriptions.
                           Without it the refs of the list items are used; null leaves the section out.
         facts: [[label, value, why it is missing]] (the first six show, the rest open on request), sections: [{ title, count, link, facts, text, list, node }],
                                                            A list item with a ref says its resource group, and its subscription when the list has several.
         flow: [{ title, text, time, current, onOpen }],   onOpen: the step opens its own record
         next: { text, steps: [], links: [{ label, href | onClick }] }, or null when nothing has to be done,
         foot: a node that stays at the bottom while the details scroll, such as the buttons of a decision,
         refs: [[label, value]], jump: { label, href }, ask,
         part: which part of the item this is, when several parts share its id and title,
         context: { entity_kind, event_type, actor, … } (what the chat is told about the item besides its name and facts),
         load: async (signal) => more of the fields above, pending: ["section title"],
         again: async () => the fields that changed, or null. Called when the stored state of a resource changed. Lists
                            replace the shown ones, and the reading position stays.
         checked: { label, at }   the fact that says when the state was read. Its time follows the reads.
       }, trigger)
       A part without content is left out. While load runs its place shows a skeleton; when it fails the
       reader sees that and can try again. A late answer for another item is dropped.
       The pin keeps the panel beside the page (same choice and same width limit as the floating panel),
       so the reader can pick the next row while it stays open. */
    const drawer = (() => {
      let run = 0;
      let abort = null;
      let watching = false;
      let deepLink = null;
      let docked = false;
      let dismissed = "";
      let refresh = null;

      const backdrop = () => document.getElementById("fdaiDrawerBackdrop");
      const isOpen = () => Boolean(backdrop() && !backdrop().hidden);

      function stop() {
        run += 1;
        if (abort) abort.abort();
        abort = null;
        refresh = null;
      }

      const partsRoot = () => document.getElementById("fdaiPartsDrawer");

      function pinButton() {
        const old = document.getElementById("fdaiDrawerPin");
        const closeBtn = document.getElementById("fdaiDrawerClose");
        if (old || !closeBtn) return old;
        const btn = el("button", "cs-btn cs-btn-sm cs-pin-btn fp-pin", tx("핀 고정", "Pin"));
        btn.type = "button";
        btn.id = "fdaiDrawerPin";
        btn.setAttribute("data-float-pin", "");
        btn.addEventListener("click", () => {
          toggleInspectorPin();
          syncPin();
        });
        const copy = document.getElementById("fdaiDrawerCopyLink");
        closeBtn.parentNode.insertBefore(btn, copy && copy.parentNode === closeBtn.parentNode ? copy : closeBtn);
        return btn;
      }

      // Pinned: the panel takes a column of its own and the page stays usable. Otherwise it covers the page.
      // Only panels drawn here can be pinned; a screen that fills the shared panel itself gets the plain one.
      function syncPin() {
        const bd = backdrop();
        const panel = document.getElementById("fdaiDrawerPanel");
        const btn = pinButton();
        if (!bd || !panel) return;
        const mine = isOpen() && Boolean(partsRoot());
        // On a phone the panel fills the screen, so there is nothing to pin it beside.
        if (btn) btn.hidden = !mine || window.innerWidth <= FdaiDetailPanelKit.SHEET_MAX_WIDTH;
        if (mine) syncInspectorPinState(true); // writes the label of every pin button
        const dock = mine && drawerPinned && canDockInspector();
        bd.classList.toggle("is-pin-docked", dock);
        document.body.classList.toggle("has-docked-drawer", dock);
        panel.setAttribute("aria-modal", String(FdaiDetailPanelKit.isModalMode(applyDetailMode(panel, dock))));
        if (dock === docked) return;
        docked = dock;
        window.requestAnimationFrame(() => window.dispatchEvent(new Event("resize"))); // charts fit the new width
      }

      function onClosed() {
        stop();
        const askBtn = document.getElementById("fdaiDrawerAskChat");
        delete askBtn?.dataset.askPrompt;
        delete askBtn?.dataset.askContext;
        dismissed = getSelectedItemFromUrl() || "";
        const root = partsRoot();
        syncPin();
        if (!root) return;
        root.remove();
        // The node or line picked on a diagram is let go together with its panel.
        const panel = document.querySelector(".panel-view[data-panel-id]:not([hidden])");
        if (panel) releaseDiagramSelection(panel, true);
      }

      function watchClose() {
        const bd = backdrop();
        if (watching || !bd) return;
        watching = true;
        new MutationObserver(() => { if (bd.hidden) onClosed(); }).observe(bd, { attributes: true, attributeFilter: ["hidden"] });
        // Another screen script may refill the shared panel while it stays open.
        new MutationObserver(syncPin).observe(document.getElementById("fdaiDrawerFacts"), { childList: true });
        window.addEventListener("resize", () => { if (isOpen()) syncPin(); });
        // The chat opens in the same place, so a pinned panel makes room for it.
        const chat = document.getElementById("fdaiChatSidebar");
        if (chat) new MutationObserver(() => { if (docked && chatOpen) closeDrawer({ viaUi: false }); }).observe(chat, { attributes: true, attributeFilter: ["hidden", "class"] });
      }

      function section(title, { count, link: more, block = "facts" } = {}, ...kids) {
        const name = el("span", "ov-dr-sec-title", clean(title));
        if (clean(count)) name.append(el("span", "ov-dr-sec-count", clean(count)));
        const head = el("div", "ov-dr-sec-head", name);
        const a = more ? link(more.label, more.href, "ov-dr-sec-link") : null;
        if (a) head.append(a);
        const sec = el("section", "ov-dr-section", head, ...kids);
        sec.setAttribute("data-drawer-block", block);
        return sec;
      }

      const text = (value, cls = "ov-dr-text") => (clean(value) ? el("p", cls, clean(value)) : null);

      // Values made for machines go to the closed references instead of the facts.
      function factGrid(rows, title, refs) {
        const told = rows.filter(Array.isArray).map(([k, v, why]) => (detailIsEmpty(v) && clean(why) ? [k, `${tx("기록 없음", "No record")} · ${clean(why)}`] : [k, v]));
        const plan = planDetailFacts(told, { title, isEn: isEn() });
        refs.push(...plan.tech);
        if (!plan.facts.length) return null;
        const line = ([k, v]) => el("div", "ov-dr-stat", el("span", "ov-dr-stat-label", k), factValue(k, v));
        const grid = el("div", "ov-dr-stat-grid is-rows", ...plan.facts.slice(0, FACTS_SHOWN).map(line));
        const rest = plan.facts.slice(FACTS_SHOWN);
        if (!rest.length) return grid;
        const more = el("button", "fp-more", tx(`${rest.length}개 더 보기`, `Show ${rest.length} more`));
        more.type = "button";
        more.addEventListener("click", () => {
          const first = line(rest[0]);
          more.replaceWith(first, ...rest.slice(1).map(line));
          first.tabIndex = -1;
          first.focus();
        });
        grid.append(more);
        return grid;
      }

      function item({ name, type, icon, sub, href, badge: mark, onOpen, ref }) {
        const safe = safeHref(href);
        const opens = typeof onOpen === "function";
        const copy = el("div", "ov-dr-item-copy", el("span", "ov-dr-item-title", clean(name) || tx("이름 없음", "Unnamed")));
        const line = clean(sub) || (type && typeof window.fdaiHumanizeAzureType === "function" ? clean(window.fdaiHumanizeAzureType(type)) : "");
        const said = productIcons.withProduct(line, ref);
        if (said) copy.append(el("span", "ov-dr-item-sub", said));
        const left = el("div", "ov-dr-item-left");
        // The product on a machine says more than the picture of a machine that the screen passed.
        const src = productIcons.icon(productIcons.ofImage(ref)) || safeHref(icon) || (type && typeof window.fdaiResolveAzureIcon === "function" ? safeHref(window.fdaiResolveAzureIcon(type, name || "", ref || "")) : "");
        if (src) {
          const img = el("img", "ov-dr-ico-sm");
          img.src = src;
          img.alt = "";
          left.append(img);
        }
        left.append(copy);
        const right = el("div", "ov-dr-item-right");
        const tag = mark ? badge(mark.text, mark.tone) : null;
        if (tag) right.append(tag);
        const node = el(opens ? "button" : safe ? "a" : "div", "ov-dr-item", el("div", "ov-dr-item-row", left, right));
        if (opens || safe) {
          const chev = el("span", "ov-dr-item-chev");
          chev.setAttribute("aria-hidden", "true");
          right.append(chev);
        }
        if (opens) {
          node.type = "button";
          node.classList.add("fp-item-btn");
          node.addEventListener("click", () => onOpen(node));
        } else if (safe) setLink(node, safe);
        return node;
      }

      function items(rows) {
        const all = rows.filter(Boolean);
        const box = el("div", "ov-dr-list", ...all.slice(0, 8).map(item));
        if (all.length <= 8) return box;
        const more = el("button", "fp-more", tx(`나머지 ${(all.length - 8).toLocaleString()}건 보기`, `Show the other ${(all.length - 8).toLocaleString()}`));
        more.type = "button";
        more.addEventListener("click", () => {
          const rest = all.slice(8).map(item);
          more.replaceWith(...rest);
          rest[0].focus();
        });
        box.append(more);
        return box;
      }

      function flowList(steps) {
        return el("ol", "fp-flow", ...steps.filter((s) => clean(s.title)).map((s) => {
          const name = el("strong", "", clean(s.title));
          if (typeof s.onOpen === "function") {
            const open = el("button", "fp-flow-open", clean(s.title));
            open.type = "button";
            open.addEventListener("click", () => s.onOpen(open));
            name.replaceChildren(open);
          }
          const li = el("li", s.current ? "is-current" : "", name);
          if (s.current) li.setAttribute("aria-current", "step");
          if (clean(s.text)) li.append(el("small", "", clean(s.text)));
          if (clean(s.time)) li.append(el("time", "", clean(s.time)));
          return li;
        }));
      }

      const usable = (links) => (links || []).filter((l) => clean(l.label) && (typeof l.onClick === "function" || safeHref(l.href)));

      function linkRows(links) {
        return el("div", "ov-dr-actions", ...links.map((l) => {
          const act = typeof l.onClick === "function";
          const node = el(act ? "button" : "a", "ov-dr-action", el("span", "ov-dr-action-label", clean(l.label)));
          if (act) {
            node.type = "button";
            node.setAttribute("data-action-surface", "none");
            node.addEventListener("click", (ev) => runBusy(node, () => l.onClick(ev)));
          } else {
            node.setAttribute("data-action-surface", "navigate");
            setLink(node, safeHref(l.href));
          }
          return node;
        }));
      }

      const NOTHING_TO_DO = /할 일[은이] 없습니다|nothing (?:needs to be done|to (?:do|fix))/i;
      const isIdle = (next) => !(next.steps || []).some(clean) && NOTHING_TO_DO.test(clean(next.text));

      // The button of the step. Beside "nothing to do" or the decision at the bottom, a button would ask
      // for something else, so every link then leads to more about the item, at the end.
      const stepLinks = (view) => (!view.next || view.foot || isIdle(view.next) ? [] : usable(view.next.links).slice(0, 1).filter((l) => !l.side));

      function nextSection(next, links) {
        const steps = (next.steps || []).map(clean).filter(Boolean);
        const say = clean(next.text) === steps[0] ? null : text(next.text);
        if (!say && !steps.length && !links.length) return null;
        const idle = isIdle(next);
        const sec = section(tx("지금 할 일", "What to do now"), { block: "actions" }, say);
        sec.classList.add(idle ? "is-idle" : "is-next");
        if (steps.length) sec.append(el("ul", "ov-dr-steps", ...steps.map((s) => el("li", "", s))));
        if (links.length) {
          const rows = linkRows(links);
          rows.firstChild.classList.add("is-primary");
          sec.append(rows);
        }
        return sec;
      }

      function references(refs) {
        const seen = new Set();
        const rows = refs.filter(([k, v]) => {
          const id = `${v}`;
          if (!clean(k) || detailIsEmpty(v) || seen.has(id)) return false;
          seen.add(id);
          return true;
        });
        if (!rows.length) return null;
        const box = el("details", "drawer-tech-details", el("summary", "", el("span", "", tx("추적 정보", "References")), el("span", "drawer-tech-hint", tx(`${rows.length}건`, String(rows.length)))));
        box.setAttribute("data-drawer-block", "evidence");
        box.append(el("div", "drawer-tech-list", ...rows.map(([k, v]) => el("div", "drawer-tech-row", el("span", "", clean(k)), el("code", "cell-mono", String(v))))));
        return box;
      }

      // The subscription and the resource group are lines of their own for one target, and part of the
      // second line when there are several.
      function targetSection(targets, refs) {
        const alone = targets.length === 1;
        const rows = targets.map((t) => (t.icon || t.type ? t : { ...t, icon: placeIcon.ofRef(t.ref) })).map((t) => {
          const sub = where.subscription(t.ref);
          if (!sub) return t;
          if (where.isSubscription(t.ref)) return { ...t, name: where.wholeName(t.ref), icon: placeIcon.SUB, type: "", sub: tx("Azure 구독 전체", "The whole Azure subscription") };
          const group = where.groupOf(t.ref);
          // A screen may have put the group in the second line already.
          const rest = clean(t.sub).split(" · ").filter((part) => part && !(group && part.toLowerCase().includes(group.toLowerCase()))).join(" · ");
          return { ...t, sub: alone ? rest : [rest, group, sub].filter(Boolean).join(" · ") };
        });
        const sec = section(tx("대상", "Affected"), { count: alone ? "" : tx(`${targets.length}개`, String(targets.length)) }, items(rows));
        const only = alone ? targets[0].ref : "";
        const grid = only ? where.grid(only, targets[0].name) : null;
        if (grid) sec.append(grid);
        if (only && where.idOf(only)) refs.push([tx("구독 ID", "Subscription ID"), where.idOf(only)]);
        return sec;
      }

      function whereSection(all) {
        const spread = where.spread(all);
        if (!spread.some((s) => s.ref)) return null;
        const known = spread.filter((s) => s.ref).length;
        return section(tx("대상 구독", "Subscriptions"), { count: known > 1 ? tx(`${known}개`, String(known)) : "" }, items(spread.map((s) => ({
          name: s.ref ? where.subscription(s.ref) : tx("구독 기록 없음", "No subscription recorded"),
          icon: s.ref ? placeIcon.SUB : "",
          badge: all.length > 1 ? { text: tx(`${s.count.toLocaleString()}건`, s.count.toLocaleString()), tone: "neutral" } : null,
        }))));
      }

      // The resource group of every resource, and the subscription when the list has several.
      function placedList(list) {
        const several = where.spread(list.map((i) => i?.ref)).length > 1;
        return items(list.map((i) => (!i || i.icon || i.type ? i : { ...i, icon: placeIcon.ofRef(i.ref) })).map((i) => {
          if (!i || !where.keyOf(i.ref)) return i;
          // A stored ID says nothing to the reader. The subscription is then the item itself.
          if (where.isSubscription(i.ref) && where.keyOf(clean(i.name))) return { ...i, name: where.wholeName(i.ref), icon: placeIcon.SUB };
          const said = `${clean(i.name)} · ${clean(i.sub)}`.toLowerCase();
          const more = [where.groupOf(i.ref), several ? where.subscription(i.ref) : ""].filter((s) => s && !said.includes(s.toLowerCase()));
          return { ...i, sub: [clean(i.sub), ...more].filter(Boolean).join(" · ") };
        }));
      }

      // status: "" | "loading" | "failed"
      function draw(root, view, status, retry, err) {
        const refs = [];
        const blocks = [];
        const summary = [].concat(view.summary || []).map((s) => text(s)).filter(Boolean);
        if (summary.length) blocks.push(section(tx("요약", "Summary"), { block: "summary" }, ...summary));
        const targets = (view.targets || []).filter((t) => t && clean(t.name)).map((t) => ({ ...t, href: t.href || resourceHref(t.ref) }));
        const placeRefs = [];
        const next = view.next === undefined ? null : nextSection(view.next || { text: tx("할 일은 없습니다.", "Nothing needs to be done.") }, stepLinks(view));
        // One target says what the step is about. A list of them would push the step out of sight.
        if (next && targets.length !== 1) blocks.push(next);
        if (targets.length) blocks.push(targetSection(targets, placeRefs));
        // Without one target, the resources in the lists say which subscriptions this is about.
        const listed = targets.length ? [] : (view.sections || []).flatMap((s) => (s?.list || []).map((i) => i?.ref)).filter(Boolean);
        // A list of subscriptions says it already.
        const places = view.where !== null && !(listed.length && listed.every(where.isSubscription)) && whereSection(view.where || listed);
        if (places) blocks.push(places);
        if (next && targets.length === 1) blocks.push(next);
        const facts = factGrid(view.facts || [], view.title, refs);
        if (facts) blocks.push(section(tx("내용", "Details"), {}, facts));
        const read = view.checked?.at && [...(facts?.querySelectorAll(".ov-dr-stat") || [])].find((row) => row.firstChild.textContent === view.checked.label);
        if (read) read.lastChild.dataset.stateChecked = view.checked.at;
        (view.sections || []).forEach((s) => {
          if (!s) return;
          const kids = [text(s.text), s.facts ? factGrid(s.facts, view.title, refs) : null, (s.list || []).length ? placedList(s.list) : null, s.node || null].filter(Boolean);
          if (kids.length) blocks.push(section(s.title, { count: s.count, link: s.link }, ...kids));
          else if (clean(s.empty)) blocks.push(section(s.title, { link: s.link }, text(s.empty, "ov-dr-text is-soft")));
        });
        if (status === "loading") {
          (view.pending && view.pending.length ? view.pending : [tx("상세 기록", "More details")]).forEach((t) => blocks.push(section(t, {}, loading(2))));
        } else if (status === "failed") {
          blocks.push(section((view.pending && view.pending[0]) || tx("상세 기록", "More details"), {}, failure(err, retry)));
        }
        const steps = (view.flow || []).filter((s) => s && clean(s.title));
        if (steps.length) blocks.push(section(tx("처리 과정", "Steps so far"), {}, flowList(steps)));
        const more = usable(view.next?.links).slice(stepLinks(view).length);
        if (more.length) blocks.push(section(tx("관련 화면", "Related screens"), { block: "links" }, linkRows(more)));
        if (!blocks.length) blocks.push(state("empty", { title: tx("기록된 상세 내용이 없습니다", "No details were recorded") }));
        const tech = references(refs.concat(view.refs || [], placeRefs));
        const opened = root.querySelector("details.drawer-tech-details")?.open === true;
        const focusInside = root.contains(document.activeElement);
        // The decision of an item stays in sight while its details scroll.
        const foot = view.foot ? el("div", "fp-dr-foot", view.foot) : null;
        root.replaceChildren(...blocks, ...[tech, foot].filter(Boolean));
        if (tech && opened) tech.open = true;
        if (focusInside) document.getElementById("fdaiDrawerClose")?.focus();
      }

      const merge = (base, more) => {
        const out = { ...base };
        Object.entries(more && typeof more === "object" ? more : {}).forEach(([k, v]) => {
          if (v === undefined || k === "id" || (v === null && k !== "next")) return;
          out[k] = Array.isArray(base[k]) && Array.isArray(v) ? base[k].concat(v) : v;
        });
        return out;
      };

      function drawHead(view) {
        const title = clean(view.title) || tx("상세 내용", "Details");
        const meta = document.getElementById("fdaiDrawerMeta");
        document.getElementById("fdaiDrawerTitle").textContent = title;
        const mark = view.badge ? badge(view.badge.text, view.badge.tone) : null;
        const line = clean(view.meta);
        meta.replaceChildren(...[mark, line && line !== title ? el("span", "", line) : null].filter(Boolean));
      }

      function open(opts, trigger) {
        const bd = backdrop();
        const host = document.getElementById("fdaiDrawerFacts");
        if (!bd || !host || !opts) return false; // the chat page has its own panel
        const fromUser = Boolean(trigger);
        // A link or a refresh never takes the place of a chat the reader has open.
        if (!fromUser && !isRecentUserGesture() && isShellChatOpen()) return false;
        watchClose();
        stop();
        const mine = run;
        dismissed = "";
        // The same part of the same item drawn again: keep the reading position, the open references and
        // the page's focus. Anything else starts at its top, also when it shares the item's id.
        const part = [opts.title, opts.part].map(clean).join("|");
        const body = host.closest(".drawer-body");
        const same = isOpen() && Boolean(opts.id) && activeDrawerItemId === String(opts.id) && partsRoot()?.dataset.part === part;
        const keepTop = same && body ? body.scrollTop : 0;
        const keepRefs = same && partsRoot()?.querySelector("details.drawer-tech-details")?.open === true;
        const held = docked && !fromUser && !document.getElementById("fdaiDrawerPanel").contains(document.activeElement) ? document.activeElement : null;
        const float = document.getElementById("fdaiFloatDrawer");
        if ((float && !float.hidden) || activeInlineInspector) closeFloatingDrawer(true);
        const seed = document.createElement("span");
        const jump = opts.jump && safeHref(opts.jump.href) ? opts.jump : null;
        const attrs = {
          title: clean(opts.title) || tx("상세 내용", "Details"),
          "item-id": opts.id ? String(opts.id) : "",
          href: jump ? safeHref(jump.href) : "",
          "href-label": jump ? clean(jump.label) : "",
        };
        Object.entries(attrs).forEach(([k, v]) => { if (v) seed.setAttribute(`data-drawer-${k}`, v); });
        const memo = !isOpen() ? captureFocusReturn(trigger instanceof Element ? trigger : null) : lastDrawerTrigger;
        openDrawerFrom(seed, { userGesture: fromUser });
        lastDrawerTrigger = memo;
        const ask = document.getElementById("fdaiDrawerAskChat");
        if (ask) {
          if (clean(opts.ask)) ask.dataset.askPrompt = clean(opts.ask);
          else delete ask.dataset.askPrompt;
          if (opts.context && typeof opts.context === "object") ask.dataset.askContext = JSON.stringify(opts.context);
          else delete ask.dataset.askContext;
        }
        const root = el("div", "ov-dr-rich");
        root.id = "fdaiPartsDrawer";
        root.setAttribute("data-parts", "");
        root.dataset.part = part;
        host.replaceChildren(root);
        drawHead(opts);
        syncPin();
        if (!same && body) body.scrollTop = 0;
        const resume = () => {
          const refs = keepRefs ? root.querySelector("details.drawer-tech-details") : null;
          if (refs) refs.open = true;
          if (keepTop && body) body.scrollTop = keepTop;
        };

        const current = () => mine === run && root.isConnected && isOpen();
        // The names can come after the first drawing. The panel is drawn once more with them.
        let last = [opts, ""];
        const show = (...now) => { last = now; draw(root, ...now); };
        if (!where.isReady()) where.load().then(() => { if (current() && where.isReady()) { const top = body?.scrollTop; draw(root, ...last); if (body) body.scrollTop = top; } });
        const fetchMore = async () => {
          if (abort) abort.abort();
          const ctl = new AbortController();
          abort = ctl;
          show(opts, "loading");
          resume();
          const shownAt = body ? body.scrollTop : 0;
          try {
            const more = await opts.load(ctl.signal);
            if (!current() || abort !== ctl) return;
            const view = merge(opts, more);
            drawHead(view);
            const moved = body && body.scrollTop !== shownAt;
            show(view, "");
            if (!moved) resume();
          } catch (err) {
            if (!current() || abort !== ctl) return;
            show(opts, "failed", fetchMore, err);
          }
        };
        if (typeof opts.again === "function") {
          refresh = async () => {
            if (last[1] === "loading") return false;
            const seen = last[0];
            const more = await opts.again();
            if (!current() || !more) return true;
            if (last[0] !== seen) return false; // something else was drawn in the meantime
            const top = body?.scrollTop;
            const spots = () => [...root.querySelectorAll("a, button, summary")];
            const at = spots().indexOf(document.activeElement);
            const all = !root.querySelector(".ov-dr-stat-grid > .fp-more");
            const view = { ...last[0] };
            Object.entries(more).forEach(([k, v]) => { if (v !== undefined) view[k] = v; });
            drawHead(view);
            const ask = document.getElementById("fdaiDrawerAskChat");
            if (ask && more.context) ask.dataset.askContext = JSON.stringify(more.context);
            show(view, ...last.slice(1));
            if (all) root.querySelector(".ov-dr-stat-grid > .fp-more")?.click();
            if (at >= 0) spots()[at]?.focus({ preventScroll: true });
            if (body) body.scrollTop = top;
            return true;
          };
        }
        if (typeof opts.load === "function") fetchMore();
        else {
          show(opts, "");
          resume();
        }
        if (held && held.isConnected) held.focus({ preventScroll: true });
        return true;
      }

      // Opens the item named in the address (a shared link, a reload, Back or Forward).
      // openById(id) returns false while the screen has no data yet; the screen calls syncLink() again later.
      function syncLink() {
        if (!deepLink) return;
        const pid = panelFromLocation() || currentPanelId;
        const open_ = deepLink[pid];
        const id = open_ ? getSelectedItemFromUrl() : "";
        if (id !== dismissed) dismissed = "";
        if (id && id !== dismissed && !(isOpen() && activeDrawerItemId === id)) open_(id);
      }
      function onLink(panelId, openById) {
        if (!deepLink) {
          deepLink = {};
          window.addEventListener("fdai:selectionchange", (ev) => { if (ev.detail?.source === "popstate") { dismissed = ""; syncLink(); } });
          window.addEventListener("fdai:panelchange", syncLink);
        }
        deepLink[panelId] = openById;
        syncLink();
      }

      // Makes a table row or card open the drawer by mouse and by keyboard.
      function bindRow(node, openRow) {
        node.setAttribute("data-fp-open", "");
        node.tabIndex = 0;
        node.setAttribute("aria-haspopup", "dialog");
        const inner = (ev) => ev.target !== node && ev.target.closest("a, button, input, select, textarea, summary");
        node.addEventListener("click", (ev) => {
          if (inner(ev) || String(window.getSelection() || "").trim()) return;
          ev.stopPropagation();
          openRow(node);
        });
        node.addEventListener("keydown", (ev) => {
          if ((ev.key !== "Enter" && ev.key !== " ") || inner(ev)) return;
          ev.preventDefault();
          ev.stopPropagation();
          openRow(node);
        });
        return node;
      }

      const close = () => closeDrawer({ viaUi: true });
      // Closes the drawer and then runs the rest. Closing can step back in the history, and that step
      // would undo an address, a tab or a screen that is changed at once.
      function closeThen(run) {
        if (isOpen()) close();
        if (!getSelectedItemFromUrl()) { run(); return; }
        let done = false;
        const go = () => { if (!done) { done = true; window.setTimeout(run, 10); } };
        window.addEventListener("popstate", go, { once: true });
        window.setTimeout(go, 300);
      }

      /** Reads the open item again. True when there is nothing left to do. */
      const freshen = async () => (isOpen() && refresh ? refresh() : true);

      return { open, isOpen, close, closeThen, onLink, syncLink, bindRow, freshen };
    })();

    return { tx, badge, severity, button, link, row, list, card, figure, figures, chips, resource, where, region, state, loading, failure, fetchJson, runBusy, portal, drawer };
  })();
  window.FdaiParts = FdaiParts;
  // </fdai-parts>

