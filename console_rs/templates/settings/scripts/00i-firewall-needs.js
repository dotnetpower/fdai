// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// The firewall part of a connection: the addresses it needs, a text to send, and a test.
// window.fdaiFirewallNeeds(id) gives one section for the detail drawer of the integrations screen.
(() => {
  const API = "/api/v1/settings/firewall-needs";
  const FEATURES_OF = {
    "integration:teams": ["teams"],
    "integration:slack": ["slack"],
    "integration:telegram": ["telegram"],
    "integration:webhooks": ["own-webhook"],
    "integration:alert-desks": ["pagerduty", "servicenow"],
    "integration:email-advisory": ["mail-logic-app", "mail-communication-services", "mail-smtp"],
    "integration:azure-alerts": ["azure-alerts"],
    "integration:document-ocr": ["document-reading"],
    "integration:easm-byok": ["attack-surface"],
    "integration:mcp": ["outside-tools"],
  };
  const parts = () => window.FdaiParts;
  const t = (ko, en) => parts().tx(ko, en);
  const words = (pair) => (pair ? t(pair.ko, pair.en) : "");
  const paths = () => window.fdaiOutboundPaths;
  const results = new Map(); // feature id -> { items, at }
  let asked = null;

  function el(tag, cls, ...kids) {
    const node = document.createElement(tag);
    if (cls) node.className = cls;
    node.append(...kids.filter(Boolean));
    return node;
  }
  const catalog = () => {
    asked ||= parts().fetchJson(API).catch((e) => { asked = null; throw e; });
    return asked;
  };
  const target = (f) => (f.hosts.length ? f.hosts.map((h) => `${h}  ${f.ports}`) : [`${t("(주소를 적어 주세요)", "(fill in the address)")}  ${f.ports}`]);

  const requestText = (features) => [
    t("FDAI 방화벽 허용 요청", "Firewall request for FDAI"),
    t("방향: 나가는 연결 (출발지: FDAI가 설치된 VNet, 대역을 적어 주세요)", "Direction: outbound (source: the VNet of FDAI, fill in its range)"),
    ...features.flatMap((f) => [`${words(f.name)}: ${words(f.purpose)}`, ...target(f).map((line) => `- ${line}`)]),
    t("위 주소는 HTTPS(TLS) 검사 대상에서 빼 주세요.", "Please leave these addresses out of the HTTPS (TLS) inspection."),
  ].join("\n");

  const resultList = (items) => parts().list(items.map((i) => ({
    badge: i.open ? parts().badge(t("열림", "Open"), "live") : parts().badge(t("막힘", "Blocked"), "sec"),
    title: i.host,
    sub: i.open ? "" : paths()?.causeWords({ ...i, private_address: false }).seen,
  })));

  function checkButton(f, status, redraw) {
    const check = parts().button({
      label: t("열렸는지 확인", "Check that it is open"),
      onClick: async () => {
        check.disabled = true;
        status.textContent = t("확인하는 중입니다. 길면 20초쯤 걸립니다.", "Checking. This can take about 20 seconds.");
        try {
          const res = await fetch(`${API}/check`, { method: "POST", headers: { "Content-Type": "application/json", accept: "application/json" }, body: JSON.stringify({ feature: f.id }) });
          if (!res.ok) throw new Error(String(res.status));
          results.set(f.id, await res.json());
          redraw();
        } catch (e) {
          status.textContent = ["401", "403"].includes(e.message) ? t("이 확인을 실행할 권한이 없습니다.", "You may not run this check.") : t("확인하지 못했습니다. 잠시 후 다시 시도해 주세요.", "The check did not run. Try again in a moment.");
          check.disabled = false;
        }
      },
    });
    return check;
  }

  function one(f, several, redraw) {
    const box = el("div", "sl-fw-feature");
    if (several) box.append(el("p", "ov-dr-text", el("strong", "", words(f.name))));
    box.append(el("pre", "fp-copy-text", target(f).join("\n")));
    for (const note of [words(f.own_address), words(f.inbound), words(f.alternative)]) if (note) box.append(el("p", "ov-dr-text is-soft", note));
    const found = results.get(f.id);
    if (found) box.append(resultList(found.items));
    if (f.testable) {
      const status = el("p", "ov-dr-text is-soft");
      status.setAttribute("role", "status");
      box.append(checkButton(f, status, redraw), status);
    } else if (f.hosts.length) {
      box.append(el("p", "ov-dr-text is-soft", t("실제 서버 이름은 연결을 설정할 때 정해지므로 여기서 미리 시험할 수 없습니다. 설정한 뒤 이 화면의 상태로 확인하세요.", "The real server name is known only after the setup, so it cannot be tested here in advance. Check the state on this screen afterwards.")));
    }
    return box;
  }

  /** The addresses of one feature, or only `hosts` of it: lines to show, and the buttons to copy and to test them. */
  async function pick(id, hosts) {
    const got = await catalog();
    const whole = got.features.find((f) => f.id === id);
    const f = { ...whole, hosts: hosts ? whole.hosts.filter((h) => hosts.includes(h)) : whole.hosts };
    const actions = el("div", "sl-int-pane");
    const draw = () => {
      const row = el("div", "toolbar-inline", parts().button({ label: t("요청 내용 복사", "Copy the request"), onClick: () => paths()?.copy(requestText([f])) }));
      const status = el("p", "wb-item-sub");
      status.setAttribute("role", "status");
      const found = results.get(f.id);
      if (f.testable) row.append(checkButton(f, status, draw));
      actions.replaceChildren(row, status, ...(found ? [resultList(found.items.filter((i) => f.hosts.includes(i.host)))] : []));
    };
    draw();
    return { network: got.network, lines: target(f), actions };
  }

  /** Tests the real server behind a wildcard, for example the one of an address that was just pasted. */
  async function checkHost(feature, host) {
    const res = await fetch(`${API}/check`, { method: "POST", headers: { "Content-Type": "application/json", accept: "application/json" }, body: JSON.stringify({ feature, host }) });
    if (!res.ok) return { failed: res.status };
    return (await res.json()).items[0];
  }

  window.fdaiFirewallNeeds = (id) => {
    const wanted = FEATURES_OF[id];
    if (!wanted) return null;
    const box = el("div", "sl-fw", parts().loading(2));
    const draw = async () => {
      try {
        const got = await catalog();
        const features = wanted.map((w) => got.features.find((f) => f.id === w)).filter(Boolean);
        box.replaceChildren(
          ...features.map((f) => one(f, features.length > 1, draw)),
          parts().button({ label: t("요청 내용 복사", "Copy the request"), onClick: () => paths()?.copy(requestText(features)) }),
        );
      } catch (e) {
        box.replaceChildren(parts().failure(e, draw));
      }
    };
    void draw();
    const several = wanted.length > 1;
    return { title: t("방화벽에서 열 주소", "Addresses to open in the firewall"), text: several ? t("쓰는 방식 하나의 주소만 열면 됩니다.", "Open only the addresses of the one that you use.") : "", node: box };
  };
  Object.assign(window.fdaiFirewallNeeds, { pick, checkHost });
})();
