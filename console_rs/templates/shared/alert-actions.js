// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    // What a person can do with several alerts at once. The alert screen and the dashboard share it.
    // The server takes at most this many alerts at once.
    const AQ_ACK_LIMIT = 200;
    const AQ_ACK = {
      url: "/api/v1/operations/observability-closed-loop/ack",
      read: (body) => ({ ok: body.acknowledged, done: body.acknowledged_count, kept: body.already_handled_count }),
      none: ["다른 사람이 이미 처리한 알림입니다.", "Somebody already handled this."],
      ko: "확인 처리",
      en: "acknowledged",
    };
    const AQ_CLOSE_DELETED = {
      url: "/api/v1/operations/alerts/deleted-resources",
      read: (body) => ({ ok: body.closed, done: body.closed_count, kept: body.kept_count }),
      none: ["그 사이 상태가 바뀌어 정리할 알림이 없습니다.", "Nothing to close, because the alerts changed in the meantime."],
      ko: "정리",
      en: "closed",
    };

    /** Records what a person decided about these alerts. Every alert keeps its own entry in the audit log. */
    async function sendOpsAlerts(act, ids, btn, readAgain) {
      if (!btn || btn.disabled || !ids.length) return;
      const label = btn.textContent;
      btn.disabled = true;
      btn.textContent = window.FdaiParts.tx("처리 중...", "Working...");
      let done = 0;
      let handled = 0;
      let said = "";
      try {
        for (let i = 0; i < ids.length && !said; i += AQ_ACK_LIMIT) {
          const part = ids.slice(i, i + AQ_ACK_LIMIT);
          const resp = await fetch(act.url, {
            method: "POST",
            headers: { "Content-Type": "application/json", Accept: "application/json" },
            body: JSON.stringify({ alert_ids: part }),
          });
          const body = await resp.json().catch(() => ({}));
          const answer = act.read(body);
          done += Number(answer.done) || 0;
          handled += Number(answer.kept) || 0;
          if (!resp.ok || !answer.ok) said = body.error || body.status || String(resp.status);
        }
      } catch (_err) {
        said = "network";
      }
      if (done || handled) readAgain();
      if (!said) {
        window.fdaiShowToast(!done
          ? window.FdaiParts.tx(...act.none)
          : ids.length === 1
          ? window.FdaiParts.tx(`알림을 ${act.ko}했습니다.`, `The alert is ${act.en}.`)
          : window.FdaiParts.tx(`알림 ${done.toLocaleString()}건을 ${act.ko}했습니다.`, `${done.toLocaleString()} alerts are ${act.en}.`));
        if (window.FdaiParts.drawer.isOpen()) window.FdaiParts.drawer.close();
        return;
      }
      btn.disabled = false;
      btn.textContent = label;
      const part = done ? window.FdaiParts.tx(`${ids.length.toLocaleString()}건 중 ${done.toLocaleString()}건만 ${act.ko}했습니다. `, `Only ${done.toLocaleString()} of ${ids.length.toLocaleString()} were ${act.en}. `) : "";
      window.fdaiShowToast(part + (said === "db_writes_disabled"
        ? window.FdaiParts.tx(`이 콘솔은 읽기 전용이라 ${act.ko}하지 못했습니다. 관리자에게 쓰기 설정을 요청하세요.`, `Not ${act.en}, because this Console is read-only. Ask an administrator to allow writes.`)
        : said === "operator_authentication_required"
        ? window.FdaiParts.tx(`로그인이 필요합니다. 다시 로그인한 뒤 ${act.ko}하세요.`, `Not ${act.en}. Sign in again, then try once more.`)
        : said === "network"
        ? window.FdaiParts.tx(`연결 문제로 ${act.ko}하지 못했습니다. 다시 시도하세요.`, `Not ${act.en}, because the connection failed. Try again.`)
        : window.FdaiParts.tx(`${act.ko}하지 못했습니다: ${said}`, `Not ${act.en}: ${said}`)));
    }
