// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    /* ---------------- ANOTHER FDAI THAT SOMEBODY INSTALLS ---------------- */
    // Its alert stays critical until an Owner says that the organization installs it. The confirmation holds
    // for one account in one resource group, ends by itself, and can be taken back here or in the list of
    // muted alerts.
    const AQ_OTHER_URL = "/api/v1/operations/other-installations";
    let aqOther = null;

    async function readOtherInstallations() {
      const got = await window.FdaiParts.fetchJson(AQ_OTHER_URL);
      if (got?.measurement_status !== "measured") throw new Error(got?.reason || "not measured");
      aqOther = got;
      return got;
    }

    const aqOtherDay = (s) => { const at = aqClock(Number(s) * 1000); return `${at.day} ${at.time}`; };

    async function aqOtherChange(id, isConfirm, button) {
      button.disabled = true;
      const saved = await aqMuteSend(`${AQ_OTHER_URL}/${isConfirm ? "confirm" : "end"}`, { id });
      button.disabled = false;
      if (!saved) return false;
      window.fdaiShowToast(isConfirm ? opsTx("우리가 한 설치로 확인했습니다. 이 설치의 알림은 낮은 등급으로 기록합니다.", "Confirmed. Alerts of this installation are recorded as low.")
        : opsTx("확인을 취소했습니다. 이 설치를 다시 긴급으로 알립니다.", "Taken back. This installation is critical again."));
      aqReadAgain();
      await readOtherInstallations().catch(() => null);
      return true;
    }

    function aqOtherButton(one, isConfirm, after) {
      const button = domEl("button", {
        type: "button",
        className: isConfirm ? "cs-btn cs-btn-accent" : "cs-btn cs-btn-sm",
        text: isConfirm ? opsTx("우리가 한 설치로 확인", "Our organization installs it") : opsTx("확인 취소", "Take it back"),
        attrs: { "data-aq-other": isConfirm ? "confirm" : "end", "data-no-float-open": "true" },
        on: { click: async () => { if (await aqOtherChange(one.id, isConfirm, button)) after(); } },
      });
      return button;
    }

    /** Fills the part of the drawer where an Owner decides. */
    async function aqPaintOther(box, id) {
      box.replaceChildren(window.FdaiParts.loading(2, opsTx("설치 확인 상태를 읽는 중", "Reading the confirmation")));
      let got;
      try {
        got = await readOtherInstallations();
      } catch (err) {
        box.replaceChildren(window.FdaiParts.failure(err, () => aqPaintOther(box, id)));
        return;
      }
      // The rest of the drawer describes the alert as it was before the decision.
      const done = () => window.FdaiParts.drawer.close();
      const one = aqList(got.installations).find((x) => x.id === id);
      const say = (text) => domEl("p", { className: "ov-dr-text", text });
      if (!one) return box.replaceChildren(say(opsTx("이 설치의 기록이 더 이상 없어 확인할 수 없습니다.", "There is no record of this installation any more, so it cannot be confirmed.")));
      const c = one.confirmation;
      const ownerOnly = got.may_change ? null : say(opsTx("소유자만 바꿀 수 있습니다.", "Only an Owner can change this."));
      if (c?.is_on) {
        return box.replaceChildren(...[
          say(opsTx(`${aqMutePerson(c, "confirmed_by")} 님이 우리가 한 설치로 확인했습니다. ${aqOtherDay(c.until)}까지 이 계정이 이 리소스 그룹에 하는 설치만 낮은 등급으로 기록합니다.`,
            `${aqMutePerson(c, "confirmed_by")} confirmed it. Until ${aqOtherDay(c.until)}, only installations by this account in this resource group are recorded as low.`)),
          got.may_change ? aqOtherButton(one, false, done) : ownerOnly,
        ]);
      }
      return box.replaceChildren(...[
        say(opsTx("확인하면 이 계정이 이 리소스 그룹에 하는 설치만 30일 동안 낮은 등급으로 기록합니다. 그룹 밖의 작업과 설치에 필요 없는 권한은 계속 긴급으로 알립니다.",
          "Once confirmed, only installations by this account in this resource group are recorded as low for 30 days. Acts outside the group and rights that an installation does not need stay critical.")),
        got.may_change ? aqOtherButton(one, true, done) : ownerOnly,
      ]);
    }

    function aqOtherSection(alert) {
      const id = opsOtherInstallation(alert)?.id;
      if (!id) return [];
      const box = domEl("div", { className: "aqo-box", attrs: { "data-aq-other-box": id } });
      aqPaintOther(box, id);
      return [{ title: opsTx("설치 확인", "Confirm the installation"), node: box }];
    }

    /** Confirmed installations for the list of muted alerts, so that each can be taken back at any time. */
    function aqOtherCards(redraw) {
      const on = aqList(aqOther?.installations).filter((one) => one.confirmation?.is_on);
      if (!on.length) return [];
      const line = (name, ...value) => domEl("div", { className: "aqm-line" }, domEl("span", { text: name }), domEl("div", null, ...value));
      return [
        domEl("h4", { className: "aqm-past", text: opsTx("우리가 한 설치로 확인한 곳", "Confirmed installations of FDAI") }),
        ...on.map((one) => domEl("div", { className: "aqm-off", attrs: { "data-aq-other-id": one.id } },
          domEl("div", null,
            domEl("strong", { text: opsTx("다른 FDAI 설치", "Installation of another FDAI") }),
            domEl("div", { className: "aqm-facts" },
              line(opsTx("어디서", "Where"), aqMutePlace(one.place)),
              line(opsTx("설치한 계정", "Installed by"), aqMutePerson({ who: one.caller }, "who")),
              line(opsTx("언제까지", "Until"), aqOtherDay(one.confirmation.until)),
              line(opsTx("확인한 사람", "Confirmed by"), aqMutePerson(one.confirmation, "confirmed_by")))),
          aqOther.may_change ? domEl("div", { className: "aqw-btns" }, aqOtherButton(one, false, redraw)) : null)),
      ];
    }
