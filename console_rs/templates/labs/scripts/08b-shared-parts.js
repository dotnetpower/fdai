// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

/* Samples of the shared parts (window.FdaiParts) on /labs/components-overview. Every value here is made up. */
// The shell script is deferred, so window.FdaiParts exists from DOMContentLoaded on.
document.addEventListener("DOMContentLoaded", () => {
  const host = document.getElementById("sharedPartsSamples");
  const P = window.FdaiParts;
  if (!host || !P) return;
  const { tx } = P;
  const wait = (ms) => new Promise((done) => window.setTimeout(done, ms));

  const sampleItem = () => ({
    title: tx("외부에서 접속할 수 있는 저장소", "Storage account open to the internet"),
    badge: { text: tx("긴급", "Critical"), tone: "critical" },
    meta: tx("예시 · 3분 전", "Sample · 3 minutes ago"),
    summary: tx("저장소의 공용 접속이 켜져 있어 인터넷에서 파일 목록을 볼 수 있습니다.", "Public access is on, so anyone on the internet can list the files."),
    targets: [{ name: "stsample01", type: "Microsoft.Storage/storageAccounts", sub: tx("저장소 · rg-sample", "Storage account · rg-sample") }],
    next: {
      steps: [tx("이 저장소를 외부에서 써야 하는지 담당자에게 확인합니다.", "Ask the owner whether it must be public."), tx("필요 없으면 공용 접속을 끕니다.", "If not, turn public access off.")],
      links: [{ label: tx("승인 대기 보기", "Open approvals"), href: "/operations/hil-queue" }],
    },
    refs: [[tx("기록 번호", "Record number"), "sample-0001"]],
    pending: [tx("판단 근거", "Evidence")],
  });
  const more = () => ({
    facts: [[tx("발견한 규칙", "Rule"), tx("저장소 공용 접속 금지", "No public storage access")], [tx("처음 발견", "First seen"), tx("오늘 09:12", "Today 09:12")], [tx("영향 범위", "Reach"), tx("파일 보관함 2개", "2 containers")]],
    flow: [
      { title: tx("발견", "Found"), time: "09:12" },
      { title: tx("원인 확인", "Cause confirmed"), text: tx("설정 변경 기록과 대조", "Matched with the change log"), time: "09:13" },
      { title: tx("승인 대기", "Waiting for approval"), time: "09:14", current: true },
    ],
  });
  const openLoaded = (from) => P.drawer.open({ ...sampleItem(), load: () => wait(700).then(more) }, from);
  let failOnce = true;
  const openFailing = (from) => {
    failOnce = true;
    P.drawer.open({ ...sampleItem(), load: async () => {
      await wait(400);
      if (failOnce) {
        failOnce = false;
        throw Object.assign(new Error("sample"), { status: 503 });
      }
      return more();
    } }, from);
  };
  const openSlow = (from) => P.drawer.open({ ...sampleItem(), load: (signal) => new Promise((_done, fail) => signal.addEventListener("abort", () => fail(signal.reason))) }, from);
  const openBare = (from) => P.drawer.open({ title: tx("기록이 없는 항목", "An item without records") }, from);

  function rows() {
    return [
      { badge: P.severity("critical"), title: tx("외부에서 접속할 수 있는 저장소", "Storage account open to the internet"), sub: tx("stsample01 · 상세 기록을 나중에 불러옴", "stsample01 · loads its details afterwards"), end: tx("3분 전", "3 min ago"), onOpen: openLoaded },
      { badge: P.severity("high"), title: tx("응답이 느려진 데이터베이스", "Database is answering slowly"), sub: tx("psql-sample · 불러오기에 실패하는 경우", "psql-sample · fails to load"), end: tx("12분 전", "12 min ago"), onOpen: openFailing },
      { badge: P.badge(tx("승인", "Approval"), "human"), title: tx("가상 머신 크기 변경", "Resize a virtual machine"), sub: tx("vm-sample · 불러오는 중인 경우", "vm-sample · still loading"), end: tx("1시간 전", "1 h ago"), onOpen: openSlow },
      { badge: P.severity("low"), title: tx("기록이 없는 항목", "An item without records"), end: tx("어제", "Yesterday"), onOpen: openBare },
    ];
  }

  function draw() {
    const manyRows = Array.from({ length: 45 }, (_, i) => ({ title: `vm-sample-${String(i + 1).padStart(2, "0")}`, sub: tx("가상 머신", "Virtual machine"), end: tx("정상", "Healthy") }));
    const filterBox = P.chips({
      label: tx("등급 필터", "Filter by severity"),
      active: "all",
      onChange: () => {},
      items: [{ key: "all", label: tx("전체", "All"), count: 4 }, { key: "critical", label: tx("긴급", "Critical"), count: 1 }, { key: "high", label: tx("높음", "High"), count: 1 }],
    });
    const pad = (...kids) => {
      const box = document.createElement("div");
      box.className = "fp-card-body fp-toolbar";
      box.append(...kids);
      return box;
    };
    const split = document.createElement("div");
    split.className = "fp-split";
    const side = document.createElement("div");
    side.className = "fp-stack";
    side.append(
      P.card({ title: tx("버튼", "Buttons"), body: pad(
        P.button({ label: tx("승인", "Approve"), kind: "main", onClick: () => wait(900) }),
        P.button({ label: tx("새로고침", "Refresh"), onClick: () => wait(900) }),
        P.button({ label: tx("나중에", "Later"), kind: "quiet", onClick: () => {} }),
        P.button({ label: tx("삭제", "Delete"), kind: "danger", onClick: () => {} }),
        P.button({ label: tx("권한 없음", "No access"), disabled: true })
      ) }),
      P.card({ title: tx("배지", "Badges"), body: pad(
        P.severity("critical"), P.severity("high"), P.severity("medium"),
        P.badge(tx("위반", "Violation"), "sec"), P.badge(tx("정상", "Healthy"), "live"), P.badge(tx("승인 대기", "Waiting"), "human"), P.badge(tx("꺼짐", "Off"), "neutral")
      ) }),
      P.card({ title: tx("필터", "Filters"), body: pad(filterBox) })
    );
    split.append(P.card({ title: tx("할 일", "To do"), count: tx("4건", "4"), link: { label: tx("전체 보기", "See all"), href: "/labs/components-data" }, body: P.list(rows()) }), side);
    const states = document.createElement("div");
    states.className = "fp-figures";
    states.append(
      P.card({ title: tx("불러오는 중", "Loading"), body: P.loading(2) }),
      P.card({ title: tx("없음", "Empty"), body: P.state("empty", { title: tx("승인을 기다리는 항목이 없습니다", "Nothing is waiting for approval") }) }),
      P.card({ title: tx("미측정", "Not measured"), body: P.state("unavailable", { text: tx("로그 수집기를 연결하면 표시됩니다.", "Shown once a log collector is connected.") }) }),
      P.card({ title: tx("실패", "Failed"), body: P.failure({ status: 503 }, () => wait(900)) })
    );
    host.replaceChildren(
      P.figures([
        { label: tx("진행 중 장애", "Open incidents"), value: 3, unit: tx("건", ""), note: tx("긴급 1건", "1 critical"), alert: true, href: "/operations/incidents" },
        { label: tx("승인 대기", "Waiting for approval"), value: 0, unit: tx("건", "") },
        { label: tx("리소스", "Resources"), value: 12840, unit: tx("개", "") },
        { label: tx("복구 시간", "Time to recover"), value: null, note: tx("완료된 복구가 없음", "No finished recovery yet") },
      ]),
      split,
      states,
      P.card({ title: tx("긴 목록", "Long list"), count: tx("45개", "45"), body: P.list(manyRows, { page: 5 }) })
    );
  }

  draw();
  window.addEventListener("fdai:locale-change", draw);
});
