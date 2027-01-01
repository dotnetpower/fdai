// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    // The rules and what they found: loads the lists of the server and puts them into the order of the screen.
    // [key, name, icon, pattern on the resource type, pattern on the English title]. The first match wins, the type first.
    const SERVICES = [
      ['k8s', ['쿠버네티스', 'Kubernetes'], 'kubernetes-services', /kubernetes|containerservice|connectedclusters|aks/, /\bkubernetes\b|\baks\b/i],
      ['vm', ['가상 머신', 'Virtual machines'], 'virtual-machine', /compute\.(vm|virtualmachine|cloudservices)|hybridcompute|virtualmachines|guestconfiguration|desktopvirtualization|virtualmachineimages|azurestackhci|avs|labservices|batch|connectedvmware|maintenance/, /\b(windows|linux) (machines|virtual)|virtual machine|\bVMs?\b/i],
      ['disk', ['디스크와 백업', 'Disks and backup'], 'disks', /disk|snapshot|recoveryservices|dataprotection|backup|siterecovery/, /\bbackup|recovery services|managed disk/i],
      ['storage', ['스토리지', 'Storage'], 'storage-account', /storage|netapp|datalake|importexport|databox|elasticsan/, /\bstorage account/i],
      ['db', ['데이터베이스', 'Databases'], 'sql-database', /sql|postgres|mariadb|cosmos|documentdb|cache|redis|database/, /\bsql\b|\bcosmos\b|postgresql|\bredis\b/i],
      ['web', ['웹 앱과 함수', 'Web apps and functions'], 'app-service-plans', /web\.|web-app|app-service|compute\.function|static|appplatform|apimanagement|api-management|signalr/, /app service|function app|api management/i],
      ['container', ['컨테이너', 'Containers'], 'container-apps', /container-registry|containerregistry|container-app|\.app\.|containerinstance|servicefabric|redhatopenshift/, /container (app|registr|instance)/i],
      ['kv', ['키와 비밀', 'Keys and secrets'], 'key-vault', /secret-store|keyvault|key-vault|managedhsm|attestation|codesigning/, /key vault|managed hsm/i],
      ['net', ['네트워크', 'Network'], 'virtual-network', /network|cdn|dns|firewall|private-endpoint|relay|nsg/, /network security|\bfirewall|private dns|virtual network|front door/i],
      ['ai', ['AI와 데이터 분석', 'AI and analytics'], 'ai-foundry', /cognitive|machinelearning|openai|llm|ai-|search|botservice|synapse|databricks|datafactory|kusto|hdinsight|streamanalytics|purview|fabric|analysisservices|powerbi|healthcare/, /machine learning|azure ai|openai|synapse|databricks|data factory/i],
      ['msg', ['메시지와 연동', 'Messaging and integration'], 'service-bus', /eventhub|eventgrid|servicebus|service-bus|event-hub|logic|notificationhubs|communication|devices|iot|integration|deviceupdate|digitaltwins/, /event hub|service bus|event grid|iot hub|logic app/i],
      ['mon', ['로그와 모니터링', 'Logs and monitoring'], 'monitor', /log-|insights|operationalinsights|monitor|observability|automation|grafana|alerts|dashboard|securityinsights/, /log analytics|activity log|diagnostic setting/i],
      ['iam', ['구독과 권한', 'Subscriptions and access'], 'subscriptions', /subscription|authorization|identity|role|aad|resource-group|policy|tenant|management/, /\bowner|\bdefender\b|guest account|\bsubscription/i],
    ];
    const SERVICE = Object.fromEntries([...SERVICES.map(([k, name]) => [k, name]), ["proc", ["규정 준수 절차", "Compliance procedures"]], ["etc", ["기타", "Other"]]]);
    const PROCEDURE = /^(Microsoft Managed Control|CMA_)/;
    const TECHNICAL = /azure|microsoft|defender|subscription|\bowners?\b|guest accounts|blocked accounts|resource|deploy|configure .*(plan|enabled|settings)|activity log|network watcher|entra|email|\bMFA\b|\[/i;
    const serviceOf = (type, name, source) => {
      if (PROCEDURE.test(name) || (source === "azure_policy" && type === "subscription" && !TECHNICAL.test(name))) return "proc";
      return (SERVICES.find(([, , , t]) => t.test(type)) || SERVICES.find(([, , , , n]) => n.test(name)) || ["etc"])[0];
    };
    const TOPICS = [
      ["threat", /ransomware|^sub-shield/i], ["log", /\blog(s|ging)?\b|diagnostic|audit|monitoring|\btrace/i],
      ["net", /private (link|endpoint|dns)|public (network|ip|access)|network|firewall|exposed|\bcors\b|port\b|inbound|internet/i],
      ["enc", /encrypt|\btls\b|\bssl\b|https|secure transfer|encryption|\btde\b|customer.managed|cmk|certificate|cert|\bkeys?\b|secret/i],
      ["id", /auth|\bMI\b|wildcard|identity|\brole|rbac|account|permission|privilege|access|owner|credential|password|\bmfa\b|admission/i],
      ["ha", /backup|zone|redundan|recover|availability|geo |resilien|high avail|multi zone|restore|versioning|snapshot policy|soft delete|purge|deletion/i],
      ["threat", /defender|vulnerab|threat|malware|update|patch|attack|extension/i], ["tag", /\btags?\b|sku|cost|unused|naming/i],
    ];
    const topicOf = (name, id = "") => {
      const words = /^(azure-builtin|kube-bench)/.test(id) ? "" : id.replace(/[.\-_]/g, " ");
      const text = `${name.replace(/^Audit /, "")} ${words}`.replace(/key ?vaults?|secret store/gi, "");
      return TOPICS.find(([, pattern]) => pattern.test(text))?.[0] || "cfg";
    };
    /** Titles that differ only in marks and in the CIS label are the same rule. */
    const sameName = (t) => String(t || "").toLowerCase().replace(/\b(automated?|manual|not scored|scored)\b/g, "").replace(/[^a-z0-9]/g, "");
    const DISTRO = [["aks", ["AKS", "AKS"]], ["cis", ["표준 쿠버네티스", "Standard Kubernetes"]], ["gke", ["GKE", "GKE"]], ["eks", ["EKS", "EKS"]], ["ack", ["ACK", "ACK"]], ["k3s", ["K3s", "K3s"]], ["rke2", ["RKE2", "RKE2"]], ["rke", ["RKE", "RKE"]], ["rh", ["OpenShift", "OpenShift"]], ["tkgi", ["TKGI", "TKGI"]]];
    // The catalog cuts some CIS titles at a dot ("127.0.0.1"), so the title comes from the rule id.
    const cisName = (id) => {
      const m = id.slice(11).match(/^(.+?)\.(\d+(?:-[\da-z]+)*|v-\d+)\.([a-z[].*)$/);
      if (!m) return null;
      const text = m[3]
        .replace(/---([a-z0-9-]+?)-(arguments?|parameter|flag|and---)/g, (_, flag, word) => ` --${flag.replace(/-/g, "\x01")} ${word}`)
        .replace(/(^|[^-])-(?!-)/g, "$1 ").replace(/\x01/g, "-").replace(/the---/g, "the --").replace(/\s+/g, " ")
        .replace(/[ .]*(automated?|manual|not scored|scored)?$/, "").trim();
      return text.length < 8 ? null : text[0].toUpperCase() + text.slice(1);
    };
    const cisVersion = (id) => id.slice(11).match(/^([a-z0-9-]+?-\d+(?:\.\d+)*(?:-[a-z][a-z0-9]*)?)\.\d+-/)?.[1] || id.slice(11).split(/[.\d]/)[0].replace(/-+$/, "");
    const SOURCE_OF = { "Azure Policy": "azure_policy" };

    /** What the rule shows in the lists. A rule that is off shows nothing but that. */
    const settle = (x) => { x.st = !x.can ? x.base : x.on ? x.base : "off"; return x; };
    const searchable = (x) => { x.hay = [NAME[x.id]?.[0], NAME[x.id]?.[1], x.ko, koName(x.n), x.n, x.id, x.t].filter(Boolean).join(" ").toLowerCase(); return x; };
    function indexOf(data) {
      const rows = data.rules.map((r) => searchable(settle({
        id: r.id, n: r.title_en || r.title_ko || r.id, ko: r.title_ko || "", t: r.type || "", src: r.source, sev: r.severity,
        m: r.detect_only ? "see" : "fix", proof: r.proof || null, can: true, on: r.on, exempt: r.exemption_allowed, violated: r.violated, checked: r.checked, at: r.at_ms,
        base: !r.judged || r.checked === 0 ? "none" : r.violated ? "bad" : "ok",
        s: serviceOf(r.type || "", r.title_en || "", r.source), p: topicOf(r.title_en || "", r.id),
      })));
      return { rules: rows, rows, byId: new Map(rows.map((x) => [x.id, x])), findings: data.findings, hits: data.hits, at: data.checked_at_ms, scope: data.scope || null, rechecks: data.rechecks || {}, whole: false };
    }
    /** Adds the thousands of rules that FDAI does not evaluate. Equal rules of several versions become one line. */
    function addReference(ix, table) {
      const seen = new Map();
      for (const [id, title, ko, type, src, sev] of table) {
        const cis = src === "kube_bench", name = (cis && cisName(id)) || String(title || ko || id).trim();
        const key = `${src}:${sameName(name)}${cis ? "" : type}`;
        let x = seen.get(key);
        if (!x) seen.set(key, x = { id, n: name.replace(/\s*(Automated?|Manual|Not Scored|Scored)$/i, ""), ko, t: type || "", src, sev, can: false, base: "ref", s: serviceOf(type || "", name, src), p: topicOf(name, id), dead: /\[deprecated\]/i.test(name) });
        if (rank[sev] < rank[x.sev]) x.sev = sev;
        if (cis) (x.v ||= new Set()).add(cisVersion(id));
      }
      const byName = new Map();
      for (const f of ix.findings) { const k = sameName(f.title); byName.set(k, (byName.get(k) || []).concat(f)); }
      const taken = new Set();
      for (const x of seen.values()) {
        if (x.v) { x.v = [...x.v].filter(Boolean).sort(); x.d = DISTRO.filter(([k]) => x.v.some((v) => v.startsWith(k))).map(([k]) => k); }
        const same = x.src === "azure_policy" && byName.get(sameName(x.n));
        if (same) { same.forEach((f) => taken.add(f.id)); Object.assign(x, { base: "bad", by: [...new Set(same.map((f) => f.source))].join(", "), f: same.map((f) => f.id) }); }
      }
      for (const f of ix.findings) {
        if (taken.has(f.id)) continue;
        const type = (ix.hits[f.id]?.[0]?.id.match(/microsoft\.[^/]+\/[^/]+/g)?.pop() || "subscription").replace("/", ".");
        seen.set(f.id, { id: f.id, n: f.title, ko: "", t: type, src: SOURCE_OF[f.source] || "defender", sev: f.severity, can: false, base: "bad", by: f.source, f: [f.id], s: serviceOf(type, f.title, ""), p: topicOf(f.title) });
      }
      const more = [...seen.values()].map((x) => searchable(settle(x)));
      ix.rows = ix.rules.concat(more);
      more.forEach((x) => ix.byId.set(x.id, x));
      ix.whole = true;
    }
    const byId = (id) => st.ix?.byId.get(id);
    const nameOf = (id) => { const x = byId(id); return x ? ruleName(x) : NAME[id] ? tx(NAME[id]) : id; };

    // ---- things to fix ----
    /** The days of each tier in the code security policy. The server sends them with every list of CVEs. */
    const DEADLINE = { P0: 3, P1: 14, P2: 30, P3: 90 };
    const dueDays = (c) => c.due_days || DEADLINE[c.priority_tier] || DEADLINE.P3;
    const dueText = (d) => T(`${d}일`, d === 1 ? "1 day" : `${d} days`);
    const DUE_KIND = { P0: ["실제 악용 확인", "Used in real attacks"], P1: ["긴급", "Critical"], P2: ["높음", "High"], P3: ["나머지", "The rest"] };
    const dueChoices = () => Object.entries(DEADLINE).map(([tier, days]) => [tier, `${dueText(days)} (${tx(DUE_KIND[tier])})`]);
    /** "긴급 (Microsoft 평가), CVSS 8.8": the word and the score can come from different raters. */
    const RATER = { microsoft: ["Microsoft 평가", "rated by Microsoft"], defender: ["Defender 평가", "rated by Defender"] };
    const rated = (c, name) => name + (RATER[c.severity_source] ? ` (${tx(RATER[c.severity_source])})` : "");
    /** An icon stands for the item only when all its resources are of one kind. */
    const commonIcon = (hits, type) => {
      const icons = new Set(hits.map((h) => azIcon(h.type, h.id, h.name)));
      return icons.size === 1 ? [...icons][0] : icons.size ? null : azIcon(type);
    };
    const exempted = (rule) => new Set((st.exempt || []).filter((e) => e.status === "active" && e.rule_id === rule).map((e) => String(e.target_node_id || "").toLowerCase()));
    function problems(ix, cves) {
      const out = [], tags = [], union = new Map();
      for (const x of ix.rules) {
        if (!x.violated) continue;
        if (/-tag\.required$/.test(x.id)) { tags.push(x); continue; }
        const free = x.exempt ? exempted(x.id) : new Set(), all = ix.hits[x.id] || [], hits = all.filter((h) => !free.has(h.id.toLowerCase()));
        const n = x.violated - (all.length - hits.length);
        if (n < 1) continue;
        const [theme, unit, title, why, todo, care] = PROBLEM[x.id] || ["ops", "res"];
        out.push({ id: x.id, sev: x.sev, theme, unit, text: { title, why, todo, care }, n, hits, rules: [x.id], icon: x.id === "sub-shield.ap-01" ? null : commonIcon(hits, x.t) });
      }
      if (tags.length) {
        const kinds = {};
        tags.forEach((x) => { kinds[x.t] = Math.max(kinds[x.t] || 0, x.violated); });
        const main = Object.entries(kinds).sort((a, b) => b[1] - a[1]), [theme, , title, why, todo] = PROBLEM.tags;
        out.push({ id: "tags", sev: "low", theme, unit: KIND_UNIT[main[0][0]] || "res", more: main.length > 1, text: { title, why, todo }, n: main[0][1], split: main, rules: tags.map((x) => x.id), icon: RG_ICON });
      }
      // Azure Policy and Defender often report the same problem twice, so both join one item.
      for (const f of ix.findings) {
        const known = REPORTED.find(([pattern]) => pattern.test(f.title)), id = known ? known[1] : f.id;
        let o = out.find((x) => x.id === id);
        if (!o) {
          const own = PROBLEM[id], [theme, unit, title, why, todo, care] = own || known?.slice(2) || ["ops", "res"];
          out.push(o = { id, sev: f.severity, theme, unit, text: { title, why, todo, care }, raw: f.title, n: 0, rules: [], outside: true });
        }
        (o.az ||= []).push(f);
        if (rank[f.severity] < rank[o.sev]) o.sev = f.severity;
        if (o.outside) o.n = Math.max(o.n, f.count);
      }
      for (const o of out) {
        const seen = new Map();
        [...o.rules, ...(o.az || []).map((f) => f.id)].forEach((id) => (id === o.id && o.hits ? o.hits : ix.hits[id] || []).forEach((h) => seen.set(h.id, h)));
        o.hits = [...seen.values()];
        if (o.outside) { o.n = Math.max(o.n, o.hits.length); o.icon = o.unit === "sub" ? SUB_ICON : commonIcon(o.hits.slice(0, 40)); }
        for (const h of o.hits) union.set(h.id, h);
      }
      return out.concat(packages(cves)).sort((a, b) => rank[a.sev] - rank[b.sev] || (b.id === "sub-shield.ap-01") - (a.id === "sub-shield.ap-01") || LAST.has(a.id) - LAST.has(b.id) || b.n - a.n);
    }
    /** The detected CVEs, one item for each place that holds the packages. */
    function packages(cves) {
      const places = {};
      for (const c of cves) {
        const [where, ...rest] = String(c.primary_product_name || "").split(" · "), what = rest.join(" · ") || where, sev = c.severity in rank ? c.severity : "low";
        const p = (places[where] ||= { sev: "low", kinds: {}, n: 0, due: DEADLINE.P3 }), k = (p.kinds[what] ||= { sev: "low", ids: [] });
        p.n += 1; p.due = Math.min(p.due, dueDays(c)); k.ids.push(c.cve_id);
        if (rank[sev] < rank[k.sev]) k.sev = sev;
        if (rank[sev] < rank[p.sev]) p.sev = sev;
      }
      return Object.entries(places).map(([where, p]) => {
        const pk = Object.entries(p.kinds).map(([name, v]) => ({ name, ...v })).sort((a, b) => rank[a.sev] - rank[b.sev] || b.ids.length - a.ids.length);
        const top = pk.filter((k) => !k.name.includes("/")).slice(0, 2).map((k) => k.name.split(/==|@/)[0]).join(", ") || pk[0].name, image = where === "container-image";
        const title = image ? ["컨테이너 이미지의 취약한 패키지", "Vulnerable packages in container images"] : where === "running-service" ? ["실행 중인 서비스의 취약한 패키지", "Vulnerable packages in running services"] : [`${where} 저장소의 취약한 패키지`, `Vulnerable packages in the ${where} repository`];
        // Defender names the resource and not the packages, so there is no package to begin with.
        if (pk.length === 1 && pk[0].name === where) return { id: `pkg:${where}`, sev: p.sev, theme: "pkg", unit: "cve", n: p.n, text: { title: [`${where}의 취약점`, `Vulnerabilities in ${where.replace(/ 외 (\d+)개$/, " and $1 more")}`], todo: ["Defender for Cloud 권장 사항에서 대상을 확인하고 새 버전으로 바꾸세요.", "Look up what is affected in the Defender for Cloud recommendations and move to newer versions."] }, due: p.due, pk, cves: p.n, bare: true, rules: [], hits: [] };
        return { id: `pkg:${where}`, sev: p.sev, theme: "pkg", unit: "pkg", n: pk.length, text: { title, why: [`${top}부터 업데이트하세요`, `Update ${top} first`] }, due: p.due, pk, cves: p.n, image, rules: [], hits: [] };
      });
    }
    const titleOf = (o) => tx(o.text.title) || (o.raw ? T(koName(o.raw), "") || plainName(o.raw) : nameOf(o.id));
    const whyOf = (o) => tx(o.text.why) || (o.text.title ? "" : T("이 규칙의 기준에 맞지 않습니다", "It does not meet this rule"));
    const amountOf = (o) => counted(o.unit, o.n) + (o.more ? T(" 외", " and more") : "");
    /** Hidden because every rule behind it is off and nobody else reported it. */
    const muted = (o) => o.rules.length > 0 && !o.az?.length && o.rules.every((id) => byId(id)?.on === false);
    /** The same problems, grouped by the resource that has them. */
    function byResource(items) {
      const res = new Map();
      for (const o of items) for (const h of o.id === "sub-shield.ap-01" ? [] : o.hits || []) {
        let x = res.get(h.id);
        if (!x) {
          const sub = !h.group, group = sub || h.id.split("/").length <= 3;
          res.set(h.id, x = { id: `res:${h.id}`, res: true, name: h.name, group: h.group || "", icon: sub ? SUB_ICON : group ? RG_ICON : azIcon(h.type, h.id, h.name) || GENERIC, items: [] });
        }
        x.items.push(o);
      }
      return res;
    }

    // ---- loading ----
    let scopeRun = 0;
    const once = {};
    const forget = (...keys) => keys.forEach((k) => { delete once[k]; delete st.err[k]; });
    const redraw = (...tabs) => { if (tabs.includes(st.tab)) draw(); };
    /** Runs a load once and draws the tabs that wait for it. */
    const load = (key, work, ...tabs) => (once[key] ||= work().then(() => { delete st.err[key]; }, (e) => { st.err[key] = e; delete once[key]; }).then(() => {
      if (key === "index") window.fdaiPageState("govLiveStatusBadge", st.err.index ? "off" : "live");
      redraw(...tabs);
    }));
    const exemptions = async () => { st.exempt = (await read(`${GOV}exemptions`)).exemptions.filter((e) => e.rule_id); };
    /** Every CVE that was found here. The server gives at most 300 of them at once. */
    async function foundCves() {
      let all = [], total;
      do {
        const d = await read(`${GOV}security/cves?runtime_only=1&limit=300&offset=${all.length}`);
        Object.assign(DEADLINE, d.deadline_days);
        if (!d.cves.length) break;
        all = all.concat(d.cves);
        total = d.summary.filtered_total;
      } while (all.length < total);
      return all;
    }
    async function detected() {
      const run = ++scopeRun, sub = subscription();
      let missing;
      const [index, cves] = await Promise.all([
        read(`${GOV}rules/index${sub === "all" ? "" : `?subscription=${encodeURIComponent(sub)}`}`), foundCves().catch((e) => { missing = e; }),
        exemptions().catch(() => { st.exempt = []; }),
      ]);
      if (run !== scopeRun) return;
      const before = st.ix;
      st.ix = indexOf(index);
      if (before?.whole) { once.reference = null; needReference(); }
      // The rules can be shown without the CVEs. The list of what needs work cannot: it would look complete.
      if (missing) throw missing;
      st.cves = cves;
      st.items = problems(st.ix, st.cves);
    }
    const needIndex = () => load("index", detected, "todo", "rules", "watch", "std");
    const needReference = () => load("reference", async () => {
      const [table] = await Promise.all([st.table || read(`${GOV}rules/reference`).then((d) => (st.table = d.rows)), needIndex()]);
      if (st.ix) addReference(st.ix, table); else throw st.err.index;
    }, "rules", "std");
    const advice = () => (once.advice ||= read(`${ADV}recommendations`).then((d) => d.items, (e) => { delete once.advice; throw e; }));
    const NEED = {
      todo: needIndex,
      rules: () => { needIndex(); needReference(); },
      path: () => load("path", async () => { st.shield = await read(`${GOV}security/subscription-shield`); }, "todo"),
      vuln: () => load("vuln", async () => { st.lens = await read(`${GOV}security/unknown-vulns`); }, "vuln"),
      watch: () => {
        needIndex();
        loadSetup();
        load("watch", async () => { st.w = (await read(`${GOV}mandatory-controls`)).controls; }, "watch");
        load("live", async () => {
          // The collector does not answer every time, so it is asked again before the state counts as unknown.
          for (let left = 3; left; left -= 1) {
            const d = await read("/api/v1/operations/mandatory-monitoring-readiness").catch(() => null);
            if (d?.console_summary) { st.live = d; break; }
            if (left > 1) await new Promise((done) => setTimeout(done, 1500));
          }
          st.liveDone = true;
        }, "watch");
        load("alerts", readWatchAlerts, "watch");
      },
      adv: () => load("adv", async () => {
        const [items, overview, evals] = await Promise.all([advice(), read(`${ADV}overview`), call(`${ADV}assessments`)]);
        Object.assign(st, { adv: items, ov: overview, evals: evals.items || [] });
      }, "adv"),
      ask: () => load("ask", async () => {
        const [queue, items] = await Promise.all([read(`${GOV}interviews/queue?limit=200`), advice().catch(() => [])]);
        const old = items.filter((i) => i.retirement_date && i.active_count).sort((a, b) => a.retirement_date.localeCompare(b.retirement_date));
        st.askTotal = queue.open_count + old.length;
        st.asks = old.map((i) => ({ id: i.id, use: i })).concat(queue.items.map((i) => ({ id: i.request_id, ask: i, wait: i.domain_kind === "framework" && !/조직·절차/.test(i.reason_unobservable_ko || "") })));
      }, "ask"),
      std: () => { needReference(); return load("std", async () => { st.std = (await read(`${GOV}frameworks/summary`)).frameworks; }, "std"); },
    };
