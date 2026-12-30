// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

/* FDAI Console v1 - Settings: what the four setup screens say.
 *
 * Turns the answers of the setup APIs into rows and drawer texts for deployment, monitoring scope,
 * environment and diagnostics. The rules that decide "confirmed", "check" and "not measured" live here.
 * No DOM access, so tests/setup_view.test.cjs runs it as is. 00e-setup-panels.js draws the result.
 *
 * Row: { id, title, sub, badge: { text, tone }, state, drawer }. state is "ok", "check" or "unknown";
 * "unknown" is never counted as done and never as a fault.
 */
(function () {
  "use strict";

  const t = (ko, en) => (window.fdaiV1I18n && typeof window.fdaiV1I18n.t === "function" ? window.fdaiV1I18n.t(ko, en) : ko);
  const facts = () => window.fdaiSettingsFacts;
  const list = (v) => (Array.isArray(v) ? v : []);
  const num = (v) => (v == null || v === "" || !Number.isFinite(Number(v)) ? "" : Number(v).toLocaleString("en-US"));
  const isNum = (v) => typeof v === "number" && Number.isFinite(v);
  const DAY_MS = 86400000;

  function timeOf(raw) {
    const ms = isNum(raw) ? (raw < 1e12 ? raw * 1000 : raw) : Date.parse(String(raw || ""));
    return Number.isFinite(ms) ? ms : null;
  }

  // Follows the display time zone that the reader chose; the year shows only when it is another year.
  function when(raw) {
    const at = timeOf(raw);
    if (at == null) return "";
    const zone = typeof document !== "undefined" ? document.documentElement.getAttribute("data-display-tz") || undefined : undefined;
    const read = (timeZone) => Object.fromEntries(new Intl.DateTimeFormat("en-US", { timeZone, year: "numeric", month: "short", day: "numeric", hour: "2-digit", minute: "2-digit", hourCycle: "h23" }).formatToParts(new Date(at)).map((p) => [p.type, p.value]));
    let p;
    try { p = read(zone); } catch (_e) { p = read(undefined); }
    const month = "JanFebMarAprMayJunJulAugSepOctNovDec".indexOf(p.month) / 3 + 1;
    const other = Number(p.year) !== new Date().getFullYear();
    return t(`${other ? `${p.year}년 ` : ""}${month}월 ${p.day}일 ${p.hour}:${p.minute}`, `${p.month} ${p.day}${other ? `, ${p.year}` : ""} ${p.hour}:${p.minute}`);
  }

  const ms = (v) => (isNum(v) ? `${v < 10 ? Number(v.toFixed(1)) : Math.round(v).toLocaleString("en-US")} ms` : "");
  const badge = (state, okText, checkText, unknownText) => (
    state === "ok" ? { text: okText || t("정상", "OK"), tone: "live" }
      : state === "check" ? { text: checkText || t("확인 필요", "Check"), tone: "sre" }
        : { text: unknownText || t("미측정", "Not measured"), tone: "neutral" });
  // Problems first, then what nobody measured, then what is fine. Order inside a group stays.
  const RANK = { check: 0, unknown: 1, ok: 2 };
  const problemsFirst = (rows) => rows.map((r, i) => [r, i]).sort((a, b) => RANK[a[0].state] - RANK[b[0].state] || a[1] - b[1]).map(([r]) => r);

  const LINKS = {
    scope: () => ({ label: t("관제 범위", "Monitoring scope"), href: "/settings/scope" }),
    provision: () => ({ label: t("배포 · 초기 설정", "Deployment and setup"), href: "/settings/provision" }),
    environment: () => ({ label: t("실행 환경 · 수집기", "Environment and collectors"), href: "/settings/environment" }),
    diagnostics: () => ({ label: t("시스템 상태 진단", "System health"), href: "/settings/diagnostics" }),
    iam: () => ({ label: t("사용자 · 권한", "Users and access"), href: "/settings/iam" }),
    live: () => ({ label: t("실시간 관제", "Live monitoring"), href: "/operations/live" }),
  };
  const links = (...names) => names.map((n) => LINKS[n]());

  /* ---------- Checks (collectors and startup checks) ---------- */

  const CHECK_TEXT = {
    "audit.append": [["운영 이력 기록 점검", "Audit write check"], ["운영 이력에 새 기록을 남길 수 있는지 확인합니다.", "Checks that new audit records can be written."]],
    "db.connection": [["데이터베이스 연결 점검", "Database connection check"], ["PostgreSQL에 연결되는지 확인합니다.", "Checks the connection to PostgreSQL."]],
    "postgres.state": [["데이터베이스 상태 점검", "Database state check"], ["운영 데이터를 저장하는 데이터베이스를 읽을 수 있는지 확인합니다.", "Checks that the operating database can be read."]],
    "ontology.ready": [["리소스 관계 자료 점검", "Resource relation check"], ["리소스 관계를 조회할 준비가 되었는지 확인합니다.", "Checks that resource relations can be queried."]],
    "policy.bundle": [["운영 정책 묶음 점검", "Policy bundle check"], ["운영 정책 묶음이 온전한지 확인합니다.", "Checks that the policy bundle is intact."]],
    "policy.compile": [["운영 정책 해석 점검", "Policy compile check"], ["운영 정책을 오류 없이 읽고 평가할 수 있는지 확인합니다.", "Checks that the operating policies compile and evaluate."]],
    "semantic.catalog": [["용어 목록 점검", "Term catalog check"], ["대화에 쓰는 운영 용어 목록을 불러왔는지 확인합니다.", "Checks that the operating term catalog is loaded."]],
    "catalog-semantic.runtime": [["용어 목록 점검", "Term catalog check"], ["대화에 쓰는 운영 용어 목록을 불러왔는지 확인합니다.", "Checks that the operating term catalog is loaded."]],
    "kill-switch.read": [["긴급 중단 스위치 점검", "Emergency stop check"], ["긴급 중단 상태를 바로 읽을 수 있는지 확인합니다.", "Checks that the emergency stop state can be read at once."]],
    "model.cross-check.0.0": [["AI 교차 검증 모델 점검", "AI cross-check model check"], ["답을 한 번 더 확인하는 AI 모델이 응답하는지 확인합니다.", "Checks that the second AI model answers."]],
    "model.embedding": [["AI 검색 모델 점검", "AI search model check"], ["의미 검색에 쓰는 AI 모델이 응답하는지 확인합니다.", "Checks that the AI model for search by meaning answers."]],
    "case-history-collector": [["장애 · 운영 사례 수집기", "Case history collector"], ["지난 장애와 운영 사례를 모아 다음 판단에 참고합니다.", "Collects past incidents and cases for later decisions."]],
    "azure-resource-graph": [["Azure 리소스 수집기", "Azure resource collector"], ["구독의 리소스 목록을 읽기 전용으로 모읍니다.", "Collects the resource list of the subscriptions, read only."]],
    "aks-workload-observer": [["AKS 워크로드 수집기", "AKS workload collector"], ["AKS의 파드와 노드 상태를 읽기 전용으로 모읍니다.", "Collects AKS pod and node state, read only."]],
    "focus-cost-export": [["Azure 비용 수집기", "Azure cost collector"], ["매일 내보내는 Azure 비용 자료를 모읍니다.", "Collects the daily Azure cost export."]],
  };
  const WHY_TEXT = {
    case_history_unconfigured: [["사례를 저장할 저장소를 아직 설정하지 않았습니다.", "No store for case history is set up yet."], ["장애와 운영 사례를 저장할 저장소를 설정하세요. 쓰지 않는다면 그대로 두어도 됩니다.", "Set up a store for incident and case history. You can leave this as it is if you do not use it."]],
    billing_export_container_unconfigured: [["비용 자료를 읽을 컨테이너가 연결되지 않았습니다.", "No container for the cost export is connected."], ["Azure 비용 내보내기 파일이 저장되는 컨테이너를 연결하세요.", "Connect the container that receives the Azure cost export."]],
    cost_management_reader_missing: [["구독의 비용 읽기 권한을 확인하지 못했습니다.", "The cost read permission on the subscription was not confirmed."], ["구독에 비용 읽기 권한이 있는지 확인하세요.", "Check the cost read permission on the subscription."]],
    audit_link_broken: [["앞 기록과 이어지지 않는 운영 이력이 있습니다.", "Some audit records do not link to the record before them."], ["운영 이력 화면에서 끊어진 기록을 확인하세요.", "Find the broken record on the audit screen."]],
    audit_log_empty: [["운영 이력이 아직 없습니다.", "There are no audit records yet."], ["운영 이력이 쌓이면 다음 점검에서 확인합니다.", "The next check will look again once records exist."]],
    audit_log_unreadable: [["운영 이력 표를 읽지 못했습니다.", "The audit table could not be read."], ["데이터베이스 연결과 읽기 권한을 확인하세요.", "Check the database connection and the read permission."]],
    not_configured: [["아직 설정하지 않았습니다.", "Not set up yet."], ["이 수집기를 쓰려면 연결 정보를 설정하세요.", "Set the connection details to use this collector."]],
  };

  function checkName(id, probe) {
    const known = facts().probeText(id, probe) || CHECK_TEXT[id];
    if (known) return { name: t(...known[0]), about: t(...known[1]) };
    return { name: t("기타 점검", "Other check"), about: t("이름이 등록되지 않은 점검입니다. 추적 정보에서 점검 ID를 확인하세요.", "This check has no registered name. See its ID under references.") };
  }

  function checkState(raw) {
    const s = String(raw || "").toLowerCase();
    if (["passed", "ok", "live", "healthy"].includes(s)) return "ok";
    if (["failed", "degraded", "error", "unhealthy"].includes(s)) return "check";
    return "unknown";
  }

  function checkRow(id, probe, { prefix, checkedAt, unknownText }) {
    const raw = String(id || "check");
    const { name, about } = checkName(raw, probe);
    // A collector that reports "live" with a failed check is a failure, not a success.
    const states = [probe.probe_status, probe.status].filter((v) => v != null && v !== "").map(checkState);
    const state = states.includes("check") ? "check" : states.includes("unknown") || !states.length ? "unknown" : "ok";
    const why = WHY_TEXT[probe.failure_class] || null;
    const at = when(probe.observed_at) || when(checkedAt);
    const result = state === "ok" ? t("이번 점검을 통과했습니다.", "The latest check passed.")
      : why ? t(...why[0])
        : state === "check" ? t("이번 점검에 실패했습니다.", "The latest check failed.") : t("아직 결과가 없습니다.", "There is no result yet.");
    const generic = raw.startsWith("identity.") ? t("로그인 설정(테넌트와 앱 정보)을 확인한 뒤 다시 점검하세요.", "Check the sign-in settings (tenant and app), then check again.")
      : /^(audit|agent-events|db|postgres|catalog)/.test(raw) ? t("데이터베이스 연결과 권한을 확인한 뒤 다시 점검하세요.", "Check the database connection and permissions, then check again.")
        : t("이 수집기의 연결 정보를 확인한 뒤 다시 점검하세요.", "Check the connection details of this collector, then check again.");
    return {
      id: `${prefix}:${raw}`,
      title: name,
      sub: state === "ok" ? [t("통과", "Passed"), ms(probe.latency_ms), at].filter(Boolean).join(" · ") : result,
      badge: badge(state, "", t("실패", "Failed"), unknownText),
      state,
      search: `${name} ${about} ${result} ${raw}`.toLowerCase(),
      raw: { id: raw, name, about, state, reason: state === "ok" ? "" : result, latency: ms(probe.latency_ms), at },
      drawer: {
        id: `${prefix}:${raw}`,
        title: name,
        badge: badge(state, "", t("실패", "Failed"), unknownText),
        summary: [about, result],
        facts: [
          [t("응답 시간", "Response time"), ms(probe.latency_ms), state === "ok" ? t("이 점검은 시간을 남기지 않습니다", "This check records no time") : t("점검하지 못해 시간이 없습니다", "No time, because the check did not run")],
          [t("마지막 확인", "Last checked"), at, t("점검 시각을 남기지 않았습니다", "The check left no time")],
          ...(probe.records_checked != null ? [[t("확인한 기록", "Records checked"), t(`${num(probe.records_checked)}건`, num(probe.records_checked))]] : []),
          ...(Number(probe.events_set_aside) > 0 ? [[t("처리하지 못해 따로 둔 이벤트", "Events set aside"), t(`${num(probe.events_set_aside)}건`, num(probe.events_set_aside))]] : []),
        ],
        next: state === "ok" ? null : { steps: [why ? t(...why[1]) : generic], links: links("diagnostics") },
        refs: [[t("점검 ID", "Check ID"), raw], [t("점검 방식", "Check type"), probe.check], [t("실패 코드", "Failure code"), probe.failure_class]],
      },
    };
  }

  function collectors(d) {
    const rows = list(d && d.collectors).map((c) => checkRow(c.id, c, { prefix: "collector", checkedAt: d.checked_at, unknownText: t("미수집", "Not collected") }));
    const count = (s) => rows.filter((r) => r.state === s).length;
    return { rows: problemsFirst(rows), total: rows.length, ok: count("ok"), check: count("check"), unknown: count("unknown") };
  }

  /* ---------- Environment ---------- */

  const VENUE = { dev: ["개발 환경", "Development"], local: ["이 컴퓨터", "This computer"], prod: ["운영 환경", "Production"], production: ["운영 환경", "Production"], staging: ["검증 환경", "Staging"] };
  function venue(raw) {
    const key = String(raw || "").trim().toLowerCase();
    return key ? (VENUE[key] ? t(...VENUE[key]) : key) : "";
  }

  const LICENSE_NOTICE = {
    "evaluation-ended": ["평가 기간이 끝났습니다", "The evaluation has ended"],
    "not-activated": ["아직 활성화하지 않았습니다", "Not activated yet"],
  };
  function license(ent) {
    const notice = String(ent && ent.notice || "").trim();
    if (!notice || !ent.observed_at) return { state: "unknown", text: "" };
    if (notice === "none") return { state: "ok", text: t("정상", "OK") };
    return { state: "check", text: LICENSE_NOTICE[notice] ? t(...LICENSE_NOTICE[notice]) : t("알림이 있습니다", "There is a notice") };
  }

  function installation(payload) {
    const d = payload && payload.data || {};
    const inst = payload && payload.installation || {};
    const lic = license(d.licensing);
    const pol = d.retention_policy_count == null ? "" : t(`${num(d.retention_policy_count)}건`, num(d.retention_policy_count));
    return [
      [t("에디션", "Edition"), t(...facts().editionText(inst.edition))],
      [t("설치 버전", "Installed version"), inst.revision || "", t("로컬 실행이라 배포 버전이 없습니다", "A local run has no deployed version")],
      [t("라이선스", "License"), lic.text, t("라이선스 확인 기록이 없습니다", "No license check was recorded")],
      [t("데이터 보존 정책", "Retention policies"), pol, t("정책 표를 읽지 못했습니다", "The policy table was not read")],
      [t("환경 설정 변경 횟수", "Environment settings revision"), num(d.environment_profile && d.environment_profile.revision), t("기록이 없습니다", "No record")],
      [t("연결 도구(MCP) 목록 버전", "Tool (MCP) list revision"), num(d.mcp_catalog && d.mcp_catalog.revision), t("기록이 없습니다", "No record")],
    ];
  }

  /* ---------- Deployment and setup ---------- */

  const PATHS = {
    hub: {
      name: ["Hub 서명 이미지", "Hub signed image"], note: ["기본", "Default"],
      about: ["Release Hub가 서명한 이미지를 내려받아 배포합니다. 서명 확인에 실패하면 배포를 멈추고, 소스 빌드로 바꾸지 않습니다.", "Deploys images signed by the Release Hub. If the signature check fails the deployment stops and never switches to a source build."],
      check: ["Hub 이미지 서명 확인", "Hub image signature check"],
      does: ["내려받은 이미지가 Release Hub의 서명과 맞는지 확인합니다.", "Checks that the downloaded image matches the Release Hub signature."],
    },
    source: {
      name: ["소스에서 빌드", "Build from source"], note: ["Hub 없이 설치", "Without the Hub"],
      about: ["저장소의 소스로 이미지를 직접 만들어 배포합니다. 기본 30일 평가판이며, 라이선스 키를 넣으면 모든 기능을 씁니다.", "Builds images from the repository. It starts as a 30-day trial; a license key opens every feature."],
      check: ["소스 이미지 빌드", "Source image build"],
      does: ["저장소의 소스로 이미지를 만듭니다. Hub 서명은 쓰지 않습니다.", "Builds the image from the repository. No Hub signature is used."],
    },
    offline: {
      name: ["오프라인 설치 묶음", "Offline bundle"], note: ["인터넷이 없는 망", "No internet"],
      about: ["인터넷이 막힌 망에 서명된 설치 묶음을 옮겨 배포합니다. 서명과 체크섬을 확인한 뒤에만 설치합니다.", "Moves a signed bundle into a network without internet. It installs only after the signature and checksum match."],
      check: ["설치 묶음 서명 · 체크섬 확인", "Bundle signature and checksum check"],
      does: ["옮겨 온 설치 묶음의 서명과 체크섬을 확인합니다.", "Checks the signature and checksum of the imported bundle."],
    },
  };
  const pathKey = (k) => (PATHS[k] ? k : "hub");
  function paths() {
    return Object.entries(PATHS).map(([key, p]) => ({ key, name: t(...p.name), note: t(...p.note), about: t(...p.about) }));
  }

  const SOURCE_NAME = { ontology_resource: ["현재 리소스 목록", "Current resource list"], arg: ["Azure 전체 조회 저장본", "Saved Azure full read"] };
  const sourceName = (raw) => (SOURCE_NAME[raw] ? t(...SOURCE_NAME[raw]) : t("리소스 목록 저장본", "Saved resource list"));
  const RUN_STATE = { complete: ["완료", "Completed", "ok"], completed: ["완료", "Completed", "ok"], succeeded: ["완료", "Completed", "ok"], failed: ["실패", "Failed", "check"], error: ["실패", "Failed", "check"], running: ["진행 중", "Running", "unknown"], started: ["진행 중", "Running", "unknown"] };

  function collectionRun(d) {
    const run = d && (d.latest_progress_run || d.progress_run);
    const id = run && (run.run_id || run.id);
    if (!id) return null;
    const known = RUN_STATE[String(run.state || run.stage || "").toLowerCase()] || ["상태 모름", "Unknown state", "unknown"];
    return { id: String(id), at: when(run.recorded_at), atMs: timeOf(run.recorded_at), text: t(known[0], known[1]), state: known[2] };
  }

  function startupChecks(d, now) {
    const ready = d && d.startup_readiness || {};
    const p = ready.payload || {};
    const at = p.recorded_at_s || ready.updated_at;
    const rows = list(p.results).map((r) => checkRow(r.probe_id, r, { prefix: "prov", checkedAt: at }));
    const missing = list(p.missing_probe_ids).map((id) => checkRow(id, { status: "missing" }, { prefix: "prov", checkedAt: "" }));
    const all = problemsFirst(rows.concat(missing));
    const ok = rows.filter((r) => r.state === "ok").length;
    const atMs = timeOf(at);
    const fresh = atMs != null && Math.abs(now - atMs) < DAY_MS;
    const state = !all.length ? "unknown" : ok === all.length && (!p.decision || p.decision === "ready") ? "ok" : "check";
    return { rows: all, ok, total: all.length, at: when(at), fresh, state, missing: missing.length };
  }

  function provision(payload, path, nowMs) {
    const d = payload && payload.data && typeof payload.data === "object" ? payload.data : payload || {};
    const now = nowMs || Date.now();
    const chosen = PATHS[pathKey(path)];
    const checks = startupChecks(d, now);
    const run = collectionRun(d);
    const ent = d.entitlement;
    const lic = license(ent);
    const snaps = list(d.snapshots);
    const live = snaps.find((s) => s.status === "active") || null;
    const liveMs = live ? timeOf(live.promoted_at) : null;
    const pre = list(d.preflight)[0] || null;
    const preDone = Boolean(pre && pre.payload && pre.payload.profile);
    const audit = list(d.startup_readiness && d.startup_readiness.payload && d.startup_readiness.payload.results).find((p) => p.probe_id === "audit.chain") || null;
    const auditState = !audit ? "unknown" : audit.check === "hash_links" ? checkState(audit.status) : checkState(audit.status) === "check" ? "check" : "unknown";
    const notRecorded = t("이 설치의 배포 기록이 없습니다", "This installation has no deployment record");
    const stages = [];
    const stage = (id, title, state, badgeText, sub, about, drawer) => {
      const mark = badge(state, badgeText[0], badgeText[1], badgeText[2]);
      stages.push({ id, title, state, sub, badge: mark, drawer: { id, title, badge: mark, meta: t(`배포 ${stages.length + 1}단계`, `Deployment step ${stages.length + 1}`), ...drawer, summary: [about].concat(drawer.summary || []) } });
    };

    stage("stage-1-entitlement", t("라이선스 확인", "License check"), lic.state, [t("확인됨", "Confirmed"), t("확인 필요", "Check")],
      lic.state === "unknown" ? t("라이선스 확인 기록이 없습니다.", "No license check was recorded.") : lic.text,
      t("이 설치를 쓸 수 있는 라이선스인지 확인합니다.", "Checks that the license allows this installation."), {
        summary: lic.state === "ok" ? t("라이선스에 문제가 없습니다.", "The license has no problem.") : lic.state === "check" ? t(`라이선스 상태: ${lic.text}.`, `License state: ${lic.text}.`) : t("아직 확인 기록이 없어 상태를 말할 수 없습니다.", "Nothing was recorded yet, so the state is not known."),
        facts: [[t("라이선스", "License"), lic.text, t("확인 기록이 없습니다", "No check was recorded")], [t("마지막 확인", "Last checked"), when(ent && ent.observed_at), t("확인 기록이 없습니다", "No check was recorded")]],
        next: lic.state === "ok" ? null : { steps: [lic.state === "check" ? t("라이선스를 갱신하거나 새 라이선스 키를 등록하세요.", "Renew the license or register a new key.") : t("핵심 제어 서비스가 실행 중인지 확인하세요. 이 서비스가 라이선스를 확인합니다.", "Check that the core control service is running. It checks the license.")], links: links(lic.state === "check" ? "environment" : "diagnostics") },
      });

    stage("stage-2-preflight", t("배포 전 환경 점검", "Pre-deployment check"), preDone ? "ok" : "unknown", [t("점검 기록 있음", "Recorded"), "", t("결과 없음", "No result")],
      preDone ? t(`${when(pre.updated_at)}에 점검했습니다.`, `Checked on ${when(pre.updated_at)}.`) : t("점검 결과가 남아 있지 않습니다.", "No check result was kept."),
      t("배포하기 전에 네트워크, 권한, 필요한 리소스가 준비되었는지 확인합니다.", "Before a deployment, checks the network, permissions and required resources."), {
        summary: preDone ? t("점검 기록이 저장되어 있습니다.", "The check was recorded.") : t("이 설치에는 점검 결과가 저장되어 있지 않습니다. 결과가 없다는 뜻이며, 실패했다는 뜻은 아닙니다.", "This installation has no stored result. That means no result, not a failure."),
        facts: [[t("점검 결과", "Result"), preDone ? t("기록 있음", "Recorded") : "", t("저장된 결과가 없습니다", "No stored result")], [t("마지막 갱신", "Last updated"), pre ? when(pre.updated_at) : "", t("기록이 없습니다", "No record")]],
        next: preDone ? null : { text: t("지금 할 일은 없습니다. 다음에 배포할 때 설치 마법사가 다시 점검합니다.", "Nothing to do now. The setup wizard checks again at the next deployment.") },
        refs: [[t("설정 변경 번호", "Settings revision"), pre && pre.payload && pre.payload.revision], [t("기록 키", "Record key"), pre && pre.key]],
      });

    stage("stage-3-signature", t(...chosen.check), "unknown", ["", "", t("배포할 때 확인", "At deployment")],
      t("배포할 때마다 새로 확인하며, 결과를 따로 저장하지 않습니다.", "Checked at every deployment. The result is not stored."), t(...chosen.does), {
        summary: t(...chosen.about),
        facts: [[t("설치 방식", "Installation method"), t(...chosen.name)], [t("확인 결과", "Result"), "", notRecorded]],
        next: { text: t("지금 할 일은 없습니다. 확인에 실패하면 배포가 멈추고 이유를 알려 줍니다.", "Nothing to do now. A failed check stops the deployment and says why.") },
      });

    const startSay = checks.state === "unknown" ? t("서비스 시작 점검 기록이 없습니다.", "No startup check was recorded.")
      : t(`${checks.total}개 중 ${checks.ok}개 통과`, `${checks.ok} of ${checks.total} passed`) + (checks.at ? ` · ${checks.at}` : "");
    stage("stage-4-db-migration", t("데이터베이스와 시작 점검", "Database and startup checks"), checks.state, [t("모두 통과", "All passed"), t("확인 필요", "Check")], startSay,
      t("핵심 서비스가 시작할 때 데이터베이스, 로그인 설정, 운영 이력을 읽을 수 있는지 확인합니다.", "At startup the core service checks the database, the sign-in settings and the audit records."), {
        summary: checks.state === "ok" ? t("모든 점검을 통과했습니다.", "Every check passed.") : checks.state === "check" ? t("통과하지 못한 점검이 있습니다.", "Some checks did not pass.") : t("아직 점검 기록이 없습니다.", "There is no check record yet."),
        facts: [[t("통과한 점검", "Passed checks"), checks.total ? `${checks.ok} / ${checks.total}` : "", t("점검 기록이 없습니다", "No check record")], [t("마지막 점검", "Last checked"), checks.at, t("점검 기록이 없습니다", "No check record")]],
        sections: [{ title: t("점검 항목", "Checks"), list: checks.rows.map((r) => ({ name: r.title, sub: r.sub, badge: r.badge, icon: "/azure-icons/monitor.svg", open: r.id })) }],
        next: checks.state === "ok" ? null : { steps: [checks.state === "check" ? t("통과하지 못한 항목을 눌러 이유를 확인하세요.", "Open a check that did not pass to see why.") : t("핵심 제어 서비스가 실행 중인지 확인하세요.", "Check that the core control service is running.")], links: links("diagnostics") },
      });

    const stale = liveMs != null && now - liveMs > DAY_MS;
    const invState = !live ? "unknown" : stale ? "check" : "ok";
    const countSay = live ? t(`리소스 ${num(live.resource_count) || "미측정"}개`, `${num(live.resource_count) || "Unmeasured"} resources`) : "";
    stage("stage-5-inventory", t("Azure 리소스 수집", "Azure resource collection"), invState, [t("수집됨", "Collected"), t("갱신 안 됨", "Out of date"), t("미수집", "Not collected")],
      live ? [countSay, when(live.promoted_at)].filter(Boolean).join(" · ") : t("아직 수집한 리소스가 없습니다.", "No resource was collected yet."),
      t("관제할 구독의 리소스와 서로의 연결 관계를 읽어 옵니다.", "Reads the resources of the monitored subscriptions and how they connect."), {
        summary: !live ? t("아직 수집한 리소스가 없습니다.", "No resource was collected yet.") : stale ? t("하루 넘게 새로 수집하지 못했습니다. 화면의 리소스 정보가 지금과 다를 수 있습니다.", "Nothing new was collected for more than a day. The resource data can differ from the current state.") : t("최근에 수집했습니다.", "Collected recently."),
        facts: [[t("리소스", "Resources"), live ? num(live.resource_count) : "", t("수집 기록이 없습니다", "Nothing was collected")], [t("연결 관계", "Connections"), live ? num(live.link_count) : "", t("수집 기록이 없습니다", "Nothing was collected")], [t("마지막 수집", "Last collected"), live ? when(live.promoted_at) : "", t("수집 기록이 없습니다", "Nothing was collected")]],
        next: invState === "ok" ? null : { steps: [t("관제 범위에서 구독이 연결되어 있는지, 수집 준비 상태에 막힌 항목이 있는지 확인하세요.", "On the monitoring scope screen, check that a subscription is connected and nothing blocks the collection.")], links: links("scope", "environment") },
        refs: [[t("저장본 ID", "Snapshot ID"), live && live.id]],
      });

    const runFailed = Boolean(run && run.state === "check" && (liveMs == null || run.atMs == null || run.atMs > liveMs));
    const coreState = checks.state === "unknown" ? "unknown" : checks.fresh && !runFailed ? "ok" : "check";
    stage("stage-6-control-plane", t("핵심 제어 서비스 연결", "Core control service"), coreState, [t("연결됨", "Connected"), t("확인 필요", "Check")],
      coreState === "ok" ? t(`${checks.at}에 상태를 알려 왔습니다.`, `Reported its state on ${checks.at}.`) : coreState === "unknown" ? t("서비스가 상태를 알려 온 적이 없습니다.", "The service never reported its state.") : runFailed ? t("마지막 수집 실행이 실패했습니다.", "The latest collection run failed.") : t("하루 넘게 상태를 알려 오지 않았습니다.", "No state was reported for more than a day."),
      t("에이전트의 일을 나누고 정책을 판단하는 서비스가 콘솔과 이어져 있는지 확인합니다.", "Checks that the service that coordinates the agents and applies the policies is connected to the console."), {
        summary: coreState === "ok" ? t("하루 안에 상태를 알려 왔습니다.", "It reported its state within the last day.") : coreState === "unknown" ? t("아직 이 서비스의 기록이 없습니다.", "There is no record of this service yet.") : runFailed ? t("서비스가 실행한 마지막 수집이 실패했습니다.", "The latest collection run of the service failed.") : t("하루 넘게 소식이 없습니다. 서비스가 멈췄을 수 있습니다.", "Nothing was heard for more than a day. The service may have stopped."),
        facts: [[t("마지막 상태 보고", "Last report"), checks.at, t("보고한 적이 없습니다", "It never reported")], [t("최근 수집 실행", "Latest collection run"), run ? [run.text, run.at].filter(Boolean).join(" · ") : "", t("실행 기록이 없습니다", "No run was recorded")]],
        next: coreState === "ok" ? null : { steps: [t("시스템 상태 진단에서 핵심 제어 서비스가 응답하는지 확인하고, 멈췄다면 다시 시작하세요.", "On the system health screen, check that the core control service answers. Restart it if it stopped.")], links: links("diagnostics") },
        refs: [[t("수집 실행 ID", "Collection run ID"), run && run.id]],
      });

    stage("stage-7-effect-verify", t("운영 이력 연결 확인", "Audit link check"), auditState, [t("이어져 있음", "Linked"), t("확인 필요", "Check")],
      auditState === "ok" ? t(`최근 기록 ${num(audit.records_checked) || "일부"}건이 서로 이어져 있습니다.`, `The latest ${num(audit.records_checked) || "few"} records are linked.`) : auditState === "check" ? t("운영 이력 점검에 실패했습니다.", "The audit check failed.") : t("연결을 확인한 기록이 없습니다.", "The links were not checked."),
      t("최근 운영 이력이 앞 기록과 끊김 없이 이어지는지 확인합니다.", "Checks that the latest audit records link to the record before them without a gap."), {
        summary: t("배포가 원하는 효과를 냈는지 확인하는 기록은 아직 만들지 않습니다.", "FDAI does not yet record whether a deployment had the intended effect."),
        facts: [[t("확인한 기록", "Records checked"), audit && audit.records_checked != null ? t(`${num(audit.records_checked)}건`, num(audit.records_checked)) : "", t("확인한 기록 수를 남기지 않았습니다", "The number was not recorded")], [t("마지막 확인", "Last checked"), audit ? checks.at : "", t("점검 기록이 없습니다", "No check record")], [t("배포 효과 확인", "Deployment effect"), "", t("아직 기록하는 기능이 없습니다", "FDAI does not record this yet")]],
        next: auditState === "check" ? { steps: [t("운영 이력 화면에서 끊어진 기록을 확인하세요.", "Find the broken record on the audit screen.")], links: [{ label: t("운영 이력", "Audit"), href: "/evidence/audit" }] } : auditState === "ok" ? null : { text: t("핵심 제어 서비스가 다음에 시작할 때 다시 확인합니다.", "The core control service checks again at its next start.") },
      });

    const resources = snaps.map((s, i) => {
      const active = s.status === "active";
      const current = s === live;
      const title = sourceName(s.source);
      const counts = [t(`리소스 ${num(s.resource_count) || "미측정"}개`, `${num(s.resource_count) || "Unmeasured"} resources`), t(`연결 관계 ${num(s.link_count) || "미측정"}개`, `${num(s.link_count) || "unmeasured"} connections`)].join(" · ");
      const mark = current ? { text: t("사용 중", "In use"), tone: "live" } : { text: active ? t("저장본", "Saved copy") : t("이전 저장본", "Earlier copy"), tone: "neutral" };
      const id = `prov:${s.id || `snapshot-${i + 1}`}`;
      return {
        id, title, state: current ? "ok" : "unknown", sub: [counts, when(s.promoted_at)].filter(Boolean).join(" · "), badge: mark,
        drawer: {
          id, title, badge: mark,
          summary: current ? t("콘솔 화면이 지금 쓰는 리소스 목록입니다.", "The resource list that the console uses now.") : t("한 번에 전체를 읽어 저장해 둔 목록입니다. 지금 화면에는 쓰지 않습니다.", "A list saved after one full read. The screens do not use it now."),
          facts: [[t("리소스", "Resources"), num(s.resource_count), t("개수를 남기지 않았습니다", "The number was not recorded")], [t("연결 관계", "Connections"), num(s.link_count), t("개수를 남기지 않았습니다", "The number was not recorded")], [t("저장 시각", "Saved"), when(s.promoted_at), t("시각을 남기지 않았습니다", "The time was not recorded")]],
          next: null,
          refs: [[t("저장본 ID", "Snapshot ID"), s.id], [t("자료 출처", "Source"), s.source]],
          jump: { label: t("리소스 화면", "Resources"), href: "/overview/resources" },
        },
      };
    });

    return { stages, readiness: checks.rows, resources, checks, run, license: lic, inventory: live ? { count: live.resource_count, at: when(live.promoted_at), atMs: Date.parse(live.promoted_at), state: invState } : null, confirmed: stages.filter((s) => s.state === "ok").length, attention: stages.filter((s) => s.state === "check").length };
  }

  /* ---------- Monitoring scope: setup checks and collection readiness ---------- */

  const nameOf = (v) => (typeof v === "string" ? v : v && typeof v === "object" ? String(v.role || v.role_name || v.name || v.type || v.resource || "") : "");

  function onboarding(payload, nowMs) {
    const d = payload && payload.data && typeof payload.data === "object" ? payload.data : payload || {};
    const onb = d.onboarding && typeof d.onboarding === "object" ? d.onboarding : null;
    const checks = startupChecks(d, nowMs || Date.now());
    const entries = list(d.effective_scope && d.effective_scope.monitoring && d.effective_scope.monitoring.entries).filter((e) => e && e.state !== "excluded");
    const scopeKnown = Boolean(d.effective_scope && d.effective_scope.monitoring && Array.isArray(d.effective_scope.monitoring.entries));
    const at = onb ? when(d.updated_at || onb.observed_at) : "";
    const missRes = onb && Array.isArray(onb.missing_resources) ? onb.missing_resources : null;
    const missRole = onb && Array.isArray(onb.missing_role_assignments) ? onb.missing_role_assignments : null;
    const noRecord = t("초기 설정 점검 기록이 없습니다", "No setup check was recorded");
    const rows = [];
    const row = (n, title, state, badgeText, sub, drawer) => {
      const id = `onb:onb-db-${n}`;
      const mark = badge(state, badgeText[0], badgeText[1], badgeText[2]);
      rows.push({ id, title, state, sub, badge: mark, drawer: { id, title, badge: mark, ...drawer } });
    };
    const measured = [t("마지막 점검", "Last checked"), at, noRecord];

    const allState = !onb || typeof onb.ready !== "boolean" ? "unknown" : onb.ready && !onb.blocked ? "ok" : "check";
    const blockedBy = onb && onb.error ? String(onb.error) : "";
    row(1, t("초기 설정 전체", "Setup as a whole"), allState, [t("완료", "Done"), onb && onb.blocked ? t("막힘", "Blocked") : t("진행 중", "In progress")],
      allState === "ok" ? t("초기 설정을 마쳤습니다.", "The setup is complete.") : allState === "check" ? t("아직 끝나지 않은 항목이 있습니다.", "Some items are not finished.") : t("점검 기록이 없습니다.", "No check was recorded."), {
        summary: [t("관제를 시작하는 데 필요한 준비를 모두 마쳤는지 보여 줍니다.", "Shows whether everything needed to start monitoring is ready."), allState === "ok" ? t("모든 준비를 마쳤습니다.", "Everything is ready.") : allState === "check" ? t("아래 항목 중 끝나지 않은 것이 있습니다.", "Some of the items below are not finished.") : t("FDAI가 이 점검을 아직 기록하지 않았습니다. 수집 준비 상태를 대신 확인하세요.", "FDAI has not recorded this check yet. Use the collection readiness instead.")],
        facts: [measured],
        sections: blockedBy ? [{ title: t("막고 있는 이유", "What blocks it"), text: blockedBy }] : [],
        next: allState === "check" ? { steps: [t("이 화면의 초기 설정 점검에서 끝나지 않은 항목부터 확인하세요.", "Start with the unfinished items of the setup check on this screen.")] } : null,
      });

    const setRow = (n, title, missing, present, ko, en, linkName) => {
      const state = !missing ? "unknown" : missing.length ? "check" : "ok";
      const names = list(missing).map(nameOf).map((s, i) => s || t(`이름 없는 항목 ${i + 1}`, `Unnamed item ${i + 1}`));
      const presentSay = present == null ? "" : t(`${num(present)}개`, num(present));
      row(n, title, state, [t("모두 확인", "All found"), t(`${num(names.length)}개 빠짐`, `${num(names.length)} missing`)],
        state === "ok" ? (presentSay ? t(`필요한 ${ko} ${presentSay}를 모두 확인했습니다.`, `All ${presentSay} required ${en} were found.`) : t(`빠진 ${ko}가 없습니다.`, `No ${en} are missing.`)) : state === "check" ? names.slice(0, 3).join(", ") + (names.length > 3 ? t(` 외 ${names.length - 3}개`, ` and ${names.length - 3} more`) : "") : t("점검 기록이 없습니다.", "No check was recorded."), {
          summary: state === "ok" ? t(`FDAI가 일하는 데 필요한 ${ko}를 모두 확인했습니다.`, `FDAI found all ${en} that it needs.`) : state === "check" ? t(`FDAI가 일하는 데 필요한 ${ko} 중 빠진 것이 있습니다.`, `Some ${en} that FDAI needs are missing.`) : t(`필요한 ${ko}가 있는지 점검한 기록이 없습니다.`, `FDAI has no record of a check for the ${en} it needs.`),
          facts: [[t("확인됨", "Found"), presentSay, noRecord], [t("빠짐", "Missing"), missing ? t(`${num(names.length)}개`, num(names.length)) : "", noRecord], measured],
          sections: names.length ? [{ title: t("빠진 항목", "Missing items"), count: t(`${names.length}개`, String(names.length)), list: names.map((x) => ({ name: x })) }] : [],
          next: state === "check" ? { steps: [linkName === "iam" ? t("빠진 역할을 할당한 뒤 다시 확인하세요. 역할을 할당하려면 Azure 관리자 권한이 필요합니다.", "Assign the missing roles, then check again. This needs Azure administrator rights.") : t("빠진 리소스를 만들거나 배포를 다시 실행하세요.", "Create the missing resources or run the deployment again.")], links: links(linkName) } : null,
        });
    };
    setRow(2, t("필요한 Azure 리소스", "Required Azure resources"), missRes, onb && onb.present_resource_count, "리소스", "resources", "provision");
    setRow(3, t("필요한 Azure 역할", "Required Azure roles"), missRole, onb && onb.present_role_count, "역할", "roles", "iam");

    const scopeState = !scopeKnown ? "unknown" : entries.length ? "ok" : "check";
    row(4, t("관제할 구독 등록", "Monitored subscriptions"), scopeState, [t("등록됨", "Registered"), t("등록 필요", "Not registered")],
      scopeState === "ok" ? t(`${num(entries.length)}개 범위를 관제합니다.`, `${num(entries.length)} scopes are monitored.`) : scopeState === "check" ? t("관제할 구독이 없습니다.", "No subscription is monitored.") : t("범위를 읽지 못했습니다.", "The scope could not be read."), {
        summary: scopeState === "ok" ? t("FDAI가 지켜보는 구독과 리소스 그룹입니다.", "The subscriptions and resource groups that FDAI watches.") : t("관제할 구독을 등록해야 리소스와 경고를 볼 수 있습니다.", "Register a subscription to see resources and alerts."),
        sections: entries.length ? [{ title: t("관제 범위", "Monitored scope"), count: t(`${entries.length}개`, String(entries.length)), list: entries.map((e) => ({ name: e.resource_group || t("구독 전체", "Whole subscription"), type: e.resource_group ? "resource-group" : "subscription", icon: e.resource_group ? "/azure-icons/resource-groups.svg" : "/azure-icons/subscriptions.svg", sub: e.subscription || e.address })) }] : [],
        next: scopeState === "ok" ? null : { steps: [t("이 화면의 Azure 범위에서 범위 설정을 누르고 구독을 고르세요.", "On this screen, choose Set scope in the Azure scope card and pick a subscription.")] },
      });

    row(5, t("서비스 시작 점검", "Service startup checks"), checks.state, [t("모두 통과", "All passed"), t("확인 필요", "Check")],
      checks.total ? t(`${checks.total}개 중 ${checks.ok}개 통과`, `${checks.ok} of ${checks.total} passed`) + (checks.at ? ` · ${checks.at}` : "") : t("점검 기록이 없습니다.", "No check was recorded."), {
        summary: checks.state === "ok" ? t("데이터베이스와 핵심 서비스가 제대로 시작했습니다.", "The database and the core service started correctly.") : checks.state === "check" ? t("시작할 때 통과하지 못한 점검이 있습니다.", "Some startup checks did not pass.") : t("서비스가 시작할 때 남기는 점검 기록이 없습니다.", "The service left no startup check."),
        facts: [[t("통과한 점검", "Passed checks"), checks.total ? `${checks.ok} / ${checks.total}` : "", t("점검 기록이 없습니다", "No check record")], [t("마지막 점검", "Last checked"), checks.at, t("점검 기록이 없습니다", "No check record")]],
        sections: [{ title: t("점검 항목", "Checks"), list: checks.rows.map((r) => ({ name: r.title, sub: r.sub, badge: r.badge, icon: "/azure-icons/monitor.svg" })) }],
        next: checks.state === "ok" ? null : { steps: [t("시스템 상태 진단에서 서비스와 데이터베이스가 응답하는지 확인하세요.", "On the system health screen, check that the services and the database answer.")], links: links("diagnostics", "environment") },
      });

    return {
      rows, at, recorded: Boolean(onb),
      done: rows.filter((r) => r.state === "ok").length,
      present: onb && onb.present_resource_count != null ? onb.present_resource_count : null,
      presentRoles: onb && onb.present_role_count != null ? onb.present_role_count : null,
      missingResources: missRes ? missRes.length : null,
      missingRoles: missRole ? missRole.length : null,
    };
  }

  const DOMAIN_TEXT = {
    inventory: [["Azure 리소스 목록", "Azure resource list"], ["구독에 있는 리소스와 설정을 읽습니다. 다른 화면 대부분이 이 자료를 씁니다.", "Reads the resources and their settings. Most other screens use this data."], "Resources"],
    rbac: [["역할 할당", "Role assignments"], ["누가 어떤 권한을 가졌는지 읽어 지나친 권한을 찾습니다.", "Reads who holds which permission, to find excessive access."]],
    policy: [["Azure Policy 준수", "Azure Policy compliance"], ["정책을 지키지 않는 리소스를 읽습니다.", "Reads the resources that break a policy."]],
    defender: [["Defender 보안 평가", "Defender security findings"], ["Defender for Cloud가 찾은 보안 문제를 읽습니다.", "Reads the security findings of Defender for Cloud."]],
    "activity-log": [["변경 기록 (Activity Log)", "Change records (Activity Log)"], ["누가 언제 리소스를 바꿨는지 읽습니다.", "Reads who changed a resource and when."]],
    "log-analytics": [["로그 (Log Analytics)", "Logs (Log Analytics)"], ["로그 작업 영역에서 로그를 조회합니다.", "Queries the log workspaces."]],
    metrics: [["성능 지표 (Azure Monitor)", "Metrics (Azure Monitor)"], ["CPU, 메모리 같은 성능 지표를 읽습니다.", "Reads metrics such as CPU and memory."]],
    cost: [["비용 (Cost Management)", "Cost (Cost Management)"], ["구독의 사용 비용을 읽습니다.", "Reads the cost of the subscriptions."]],
    "entra-aks": [["Entra ID · 비공개 AKS", "Entra ID and private AKS"], ["로그인 위험 정보와, 밖에서 접속할 수 없는 AKS 클러스터의 상태를 읽습니다.", "Reads sign-in risk data and the state of AKS clusters that cannot be reached from outside."]],
  };
  const DOMAIN_NEXT = [
    [/^graph_permission_not_checked/, ["로그인 위험 정보를 쓰려면 Entra 관리자에게 아래 명령을 전달해 Graph 앱 권한을 받으세요. 쓰지 않으면 그대로 두어도 됩니다.", "To use sign-in risk data, send the command below to an Entra administrator, who grants the Graph app permissions. You can leave this as it is if you do not use it."]],
    [/^aks_private_cluster/, ["배포 · 초기 설정의 비공개 클러스터 연결에서 수집 방식을 고르세요.", "On the deployment screen, choose how to collect from the private cluster."]],
    [/^entra_or_aks_not_measured/, ["먼저 Azure 리소스 목록 수집을 정상으로 만드세요.", "First get the Azure resource list working."]],
    [/^log_analytics_public_query/, ["작업 영역에 비공개 연결을 만들거나 공용 쿼리를 허용하세요.", "Create a private link to the workspace, or allow public queries."]],
    [/^scope_access_lost/, ["구독의 읽기 권한이 사라졌는지 확인하고 다시 할당하세요.", "Check whether the read permission on the subscription was removed, and assign it again."]],
    [/^collector_not_yet/, ["연결한 직후라면 첫 수집이 끝날 때까지 기다리세요. 계속 비어 있으면 필요한 역할을 할당하세요.", "Right after connecting, wait for the first collection. If it stays empty, assign the required role."]],
  ];

  function readiness(data) {
    const rows = list(data && data.domains).map((d) => {
      const known = DOMAIN_TEXT[d.domain];
      const title = known ? t(...known[0]) : t(d.labelKo || d.label || "", d.label || d.labelKo || "");
      const state = d.status === "ready" ? "ok" : d.status === "degraded" || d.status === "partial" ? "check" : "unknown";
      const mark = d.status === "partial" ? { text: t("일부만", "Partial"), tone: "sre" } : badge(state, t("수집 중", "Collecting"), t("막힘", "Blocked"), t("미수집", "Not collected"));
      const why = d.reasonCode ? t(...facts().readinessReason(d.reasonCode)) : "";
      const id = `scope:readiness-${d.domain}`;
      const step = (DOMAIN_NEXT.find(([re]) => re.test(String(d.reasonCode || ""))) || [0, ["필요한 역할이 있는지 확인하고, 없으면 관리자에게 아래 명령을 전달하세요.", "Check the required role. If it is missing, send the command below to an administrator."]])[1];
      const nextLinks = /^aks_private/.test(d.reasonCode || "") ? links("provision") : links("iam");
      return {
        id, domain: d.domain, title, state, badge: mark,
        sub: state === "ok" ? t("정상으로 수집하고 있습니다.", "Collected normally.") : why || t("이유를 남기지 않았습니다.", "No reason was recorded."),
        command: state === "ok" ? "" : String(d.adminHandoffCli || ""),
        partial: d.status === "partial",
        drawer: {
          id, title, badge: mark,
          summary: [known ? t(...known[1]) : "", state === "ok" ? t("정상으로 수집하고 있습니다.", "Collected normally.") : why],
          facts: [[t("필요한 역할", "Required role"), d.requiredRole], [t("필요한 리소스 공급자", "Required resource provider"), d.requiredProvider]],
          next: state === "ok" ? null : { steps: [t(...step)], links: nextLinks },
          refs: [[t("이유 코드", "Reason code"), d.reasonCode]],
        },
      };
    });
    rows.sort((x, y) => x.partial - y.partial); // blocked before partial
    return { rows: problemsFirst(rows), total: rows.length, ok: rows.filter((r) => r.state === "ok").length, check: rows.filter((r) => r.state === "check").length, privateAks: list(data && data.privateAksClusters).length };
  }

  /* ---------- Diagnostics ---------- */

  const SERVICE_TEXT = {
    "fdai-operator-service": [["운영자 API 서비스", "Operator API service"], ["로그인, 권한, 설정과 운영 데이터 조회를 맡습니다.", "Handles sign-in, access, settings and operating data."]],
    "fdai-document-ingestion-api": [["문서 수집 API", "Document intake API"], ["올린 런북과 정책 문서를 받아 검사합니다.", "Receives and checks uploaded runbooks and policy documents."]],
    "fdai-document-processing-worker": [["문서 처리 워커", "Document processing worker"], ["문서에서 글자를 읽어 검색할 수 있게 만듭니다.", "Reads the text of documents and makes it searchable."]],
    "fdai-isolated-executor": [["격리 실행기", "Isolated executor"], ["승인된 조치만 별도 계정으로 실행합니다.", "Runs approved actions only, under a separate account."]],
    "fdai-core-control-plane": [["핵심 제어 서비스", "Core control service"], ["에이전트의 작업을 조율하고 정책을 판단합니다.", "Coordinates the agents and applies the policies."]],
    "fdai-system-knowledge-service": [["시스템 지식 서비스", "System knowledge service"], ["저장된 지식과 그 출처를 검색합니다.", "Searches stored knowledge and its sources."]],
  };

  function uptime(svc) {
    const s = Number(svc.uptime_seconds);
    if (svc.uptime_seconds == null || !Number.isFinite(s)) return "";
    const day = Math.floor(s / 86400), h = Math.floor((s % 86400) / 3600), m = Math.floor((s % 3600) / 60);
    if (day) return t(`${day}일 ${h}시간`, `${day}d ${h}h`);
    if (h) return t(`${h}시간 ${m}분`, `${h}h ${m}m`);
    return m ? t(`${m}분`, `${m}m`) : t(`${Math.floor(s)}초`, `${Math.floor(s)}s`);
  }

  function services(data, checkedAt) {
    const rows = list(data && data.services).map((svc) => {
      const key = String(svc.service || "");
      const known = SERVICE_TEXT[key];
      const title = known ? t(...known[0]) : key || t("이름 없는 서비스", "Unnamed service");
      const measured = svc.measurement_state === "measured";
      const outside = !measured && svc.expected === false;
      const state = measured ? (svc.status === "healthy" ? "ok" : "check") : outside ? "unknown" : "check";
      const mark = badge(state, "", measured ? t("응답 이상", "Unhealthy") : t("응답 없음", "No answer"), t("점검 안 함", "Not checked"));
      const say = state === "ok" ? t("정상으로 응답하고 있습니다.", "It answers normally.")
        : outside ? t("이 설치에는 이 서비스의 주소가 없어 점검하지 않습니다. 고장이 아닙니다.", "This installation has no address for the service, so it is not checked. This is not a fault.")
          : measured ? t("응답했지만 정상 상태가 아닙니다.", "It answered, but not as healthy.") : t("주소가 설정되어 있지만 응답하지 않습니다.", "An address is set, but the service does not answer.");
      const none = outside ? t("점검하지 않는 서비스입니다", "This service is not checked") : t("응답이 없어 알 수 없습니다", "Unknown, because it did not answer");
      const notGiven = measured ? t("서비스가 알려 주지 않았습니다", "The service did not report it") : none;
      return {
        id: `service:${key}`, service: key, title, state, badge: mark, outside,
        port: svc.port != null ? String(svc.port) : "",
        answer: !measured ? "" : svc.http_status === 200 ? t("정상", "OK") : t(`오류 ${svc.http_status ?? ""}`.trim(), `Error ${svc.http_status ?? ""}`.trim()),
        latency: measured ? ms(svc.latency_ms) : "", latencyMs: measured ? svc.latency_ms : null,
        memory: measured && svc.rss_mb != null ? `${num(svc.rss_mb)} MB` : "",
        uptime: measured ? uptime(svc) || String(svc.uptime || "") : "",
        drawer: {
          id: `service:${key}`, title, badge: mark,
          summary: [known ? t(...known[1]) : "", say],
          facts: [
            [t("응답 시간", "Response time"), measured ? ms(svc.latency_ms) : "", notGiven],
            [t("메모리", "Memory"), measured && svc.rss_mb != null ? `${num(svc.rss_mb)} MB` : "", notGiven],
            [t("계속 켜져 있던 시간", "Uptime"), measured ? uptime(svc) || svc.uptime : "", notGiven],
            [t("마지막 점검", "Last checked"), checkedAt, t("점검 기록이 없습니다", "No check record")],
          ],
          next: state === "ok" ? null : outside
            ? { text: t("지금 할 일은 없습니다. 이 서비스를 쓰려면 주소를 설정한 뒤 다시 진단하세요.", "Nothing to do now. To use this service, set its address and check again.") }
            : { steps: [measured ? t("서비스 로그와 데이터베이스 연결을 확인하세요.", "Check the service log and the database connection.") : t("서비스가 실행 중인지 확인하고, 멈췄다면 다시 시작하세요.", "Check that the service is running. Restart it if it stopped."), t("그다음 지금 다시 진단을 눌러 확인하세요.", "Then choose Check again now.")], links: links("live", "environment") },
          refs: [[t("서비스 이름", "Service name"), key], [t("점검 주소", "Check address"), svc.port != null ? `:${svc.port}${svc.healthz_path || "/healthz"}` : ""], [t("응답 코드", "Response code"), svc.http_status]],
        },
      };
    });
    // Services without an address come last; they are not faults.
    const sorted = rows.slice().sort((a, b) => (a.outside - b.outside) || RANK[a.state] - RANK[b.state]);
    const expected = rows.filter((r) => !r.outside);
    return { rows: sorted, total: rows.length, expected: expected.length, ok: expected.filter((r) => r.state === "ok").length, bad: expected.filter((r) => r.state === "check"), outside: rows.length - expected.length };
  }

  const COMPONENT_TEXT = {
    postgres: [["데이터베이스 (PostgreSQL)", "Database (PostgreSQL)"], ["운영 데이터와 이력을 저장합니다.", "Stores the operating data and history."], "/azure-icons/postgresql.svg"],
    "event-bus": [["에이전트 이벤트 저장소", "Agent event store"], ["에이전트가 주고받는 이벤트를 저장하고 차례대로 전달합니다.", "Stores the events between agents and delivers them in order."], "/azure-icons/monitor.svg"],
    "ontology-cache": [["보존 정책 · 연결 도구 목록", "Retention policies and tool list"], ["기록을 얼마나 보관할지와 연결 도구(MCP) 목록을 담은 표입니다.", "The tables that hold the retention rules and the tool (MCP) list."], "/azure-icons/cache-redis.svg"],
    "identity-keyvault": [["로그인 설정 · 운영 이력", "Sign-in settings and audit"], ["로그인 설정이 채워져 있는지, 운영 이력이 이어져 있는지 확인합니다.", "Checks that the sign-in settings are filled in and the audit records are linked."], "/azure-icons/key-vault.svg"],
  };
  const passWord = (raw) => { const s = checkState(raw); return s === "ok" ? t("통과", "Passed") : s === "check" ? t("실패", "Failed") : ""; };

  function components(data, checkedAt) {
    const inf = data && data.infrastructure || {};
    const rows = list(inf.components).map((c) => {
      const cid = String(c.id || "component");
      const known = COMPONENT_TEXT[cid];
      const title = known ? t(...known[0]) : String(c.name || t("기타 구성 요소", "Other component"));
      const measured = c.measurement_status === "measured" || c.measurement_state === "measured";
      const state = !measured ? "unknown" : c.status === "healthy" ? "ok" : "check";
      const tech = c.tech && typeof c.tech === "object" ? c.tech : {};
      const conn = String(tech.connections || "").split("/").map(Number);
      const connText = conn.length === 2 && conn.every(Number.isFinite) ? t(`${conn[1]}개 중 ${conn[0]}개 사용`, `${conn[0]} of ${conn[1]} in use`) : "";
      const lat = tech.db_latency_ms != null ? ms(Number(tech.db_latency_ms)) : tech.latency_ms ? ms(parseFloat(tech.latency_ms)) : "";
      const none = t("점검 기록이 없습니다", "No check record");
      const own = cid === "postgres"
        ? [[t("응답 시간", "Response time"), lat, none], [t("저장 용량", "Storage used"), facts().sizeText(tech.database_size), none], [t("연결 수", "Connections"), connText, none], [t("운영 이력", "Audit records"), tech.audit_log_count != null ? t(`${num(tech.audit_log_count)}건`, num(tech.audit_log_count)) : "", none], [t("AI 호출 기록", "AI call records"), tech.llm_invocation_count != null ? t(`${num(tech.llm_invocation_count)}건`, num(tech.llm_invocation_count)) : "", none]]
        : cid === "ontology-cache" ? [[t("보존 정책", "Retention policies"), tech.retention_policy_count != null ? t(`${num(tech.retention_policy_count)}건`, num(tech.retention_policy_count)) : "", none], [t("표 읽기", "Table read"), passWord(tech.probe_status), none]]
          : cid === "identity-keyvault" ? [[t("로그인 설정", "Sign-in settings"), passWord(tech.identity_status), none], [t("운영 이력 연결", "Audit links"), passWord(tech.audit_chain_status), none]]
            : [[t("읽기 · 쓰기", "Read and write"), passWord(tech.probe_status), none], [t("응답 시간", "Response time"), lat, none]];
      const shown = own.filter((f) => f[1]);
      const mark = badge(state, "", t("응답 이상", "Unhealthy"));
      const step = cid === "postgres" ? t("데이터베이스가 실행 중인지, 연결 설정이 맞는지 확인하세요.", "Check that the database is running and its connection settings are right.")
        : cid === "identity-keyvault" ? t("로그인 설정(테넌트와 앱 정보)과 운영 이력 화면을 확인하세요.", "Check the sign-in settings (tenant and app) and the audit screen.")
          : t("핵심 제어 서비스와 데이터베이스 연결을 확인하세요.", "Check the core control service and its database connection.");
      return {
        id: `infra:${cid}`, component: cid, title, state, badge: mark, icon: known ? known[2] : "/azure-icons/monitor.svg", latency: lat, connections: connText,
        sub: !measured ? t("점검 기록이 없습니다.", "No check was recorded.") : (cid === "postgres" ? shown.slice(0, 3).map((f) => f[1]) : shown.map((f) => `${f[0]} ${f[1]}`)).join(" · "),
        drawer: {
          id: `infra:${cid}`, title, badge: mark,
          summary: [known ? t(...known[1]) : "", state === "ok" ? t("정상으로 동작하고 있습니다.", "It works normally.") : state === "check" ? t("점검에 실패했거나 정상 상태가 아닙니다.", "The check failed or the state is not healthy.") : t("아직 점검 결과가 없습니다.", "There is no check result yet.")],
          facts: own.concat([[t("마지막 점검", "Last checked"), checkedAt, none]]),
          next: state === "ok" ? null : { steps: [step], links: links("environment", "live") },
          refs: [[t("구성 요소 ID", "Component ID"), cid], [t("연결 주소", "Address"), tech.endpoint], [t("점검 ID", "Check ID"), tech.probe_id || tech.identity_probe]],
        },
      };
    });
    const profile = inf.optional_runtime_profile;
    const profileMark = { text: t("요청할 때만", "On request"), tone: "neutral" };
    const extra = {
      id: "infra:runtime-profile", component: "runtime-profile", title: t("메모리 · CPU 상세 분석", "Memory and CPU profile"), state: "unknown", badge: profileMark, icon: "/azure-icons/monitor.svg",
      sub: t("평소에는 수집하지 않습니다.", "Not collected by default."),
      drawer: {
        id: "infra:runtime-profile", title: t("메모리 · CPU 상세 분석", "Memory and CPU profile"), badge: profileMark,
        summary: [t("서비스가 메모리와 CPU를 어디에 쓰는지 자세히 분석한 자료입니다.", "A detailed look at where a service uses memory and CPU."), t("서비스에 부담을 주므로 진단을 요청할 때만 수집합니다. 값이 없는 것이 정상입니다.", "It costs service time, so it is collected only when a diagnosis asks for it. No value here is normal.")],
        facts: [[t("수집한 자료", "Collected data"), profile && /^measured$/.test(profile.measurement_state || "") ? t("있음", "Available") : "", t("요청한 적이 없습니다", "Never requested")]],
        next: null,
      },
    };
    return { rows: problemsFirst(rows).concat(rows.length ? [extra] : []), total: rows.length, ok: rows.filter((r) => r.state === "ok").length, check: rows.filter((r) => r.state === "check").length };
  }

  window.fdaiSetupView = { links, provision, paths, onboarding, readiness, collectors, installation, venue, license, services, components, when, problemsFirst };
})();
