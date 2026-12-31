// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    /* One way to write a moment, for every screen and in both languages. The zone is the one the reader chose.
         short   "1월 1일 01:36"        lists and tables
         exact   "1월 1일 01:36:22"     drawers and tooltips
         clock   "01:36:22"             where the day is known and the order matters
         recent  the clock today, otherwise short
         day     "1월 1일"
         span    "1월 1일 01:36 ~ 02:10"
         ago     "3분 전"
       The year shows only for a moment that is more than half a year away, and the zone only when it is not Korea.
       A value that is no moment gives "", so that the screen can say why it is missing.
       Files, exports and requests keep ISO time. Checked by console_rs/tests/screen_words.test.cjs. */
    window.fdaiTime = (() => {
      const HALF_YEAR = 183 * 86400000;
      const zone = () => (document.documentElement.getAttribute("data-fdai-tz") === "UTC" ? "UTC" : "Asia/Seoul");
      const isEn = () => document.documentElement.lang.toLowerCase().startsWith("en");
      const parse = (raw) => {
        if (raw === null || raw === undefined || raw === "") return null;
        const ms = raw instanceof Date ? raw.getTime() : typeof raw === "number" ? raw : Date.parse(String(raw));
        return Number.isFinite(ms) ? ms : null;
      };
      const formats = {};
      const read = (ms) => {
        const tz = zone();
        formats[tz] ??= new Intl.DateTimeFormat("en-US", { timeZone: tz, hourCycle: "h23", year: "numeric", month: "short", day: "numeric", hour: "2-digit", minute: "2-digit", second: "2-digit" });
        return Object.fromEntries(formats[tz].formatToParts(ms).map((p) => [p.type, p.value]));
      };
      const MONTHS = "JanFebMarAprMayJunJulAugSepOctNovDec";
      const dayOf = (p, year) => (isEn()
        ? `${p.month} ${p.day}${year ? `, ${p.year}` : ""}`
        : `${year ? `${p.year}년 ` : ""}${MONTHS.indexOf(p.month) / 3 + 1}월 ${p.day}일`);
      const write = (raw, make) => {
        const ms = parse(raw);
        return ms === null ? "" : make(read(ms), Math.abs(Date.now() - ms) > HALF_YEAR, ms);
      };
      const tail = () => (zone() === "UTC" ? " UTC" : "");
      const gap = () => (isEn() ? ", " : " ");
      const day = (raw) => write(raw, dayOf);
      const clock = (raw) => write(raw, (p) => `${p.hour}:${p.minute}:${p.second}${tail()}`);
      const short = (raw) => write(raw, (p, year) => `${dayOf(p, year)}${gap()}${p.hour}:${p.minute}${tail()}`);
      const exact = (raw) => write(raw, (p, year) => `${dayOf(p, year)}${gap()}${p.hour}:${p.minute}:${p.second}${tail()}`);
      const sameDay = (a, b) => day(a) === day(b) && read(parse(a)).year === read(parse(b)).year;
      const recent = (raw) => (parse(raw) === null ? "" : sameDay(raw, Date.now()) ? clock(raw) : short(raw));
      const span = (from, to) => {
        const [a, b] = [short(from), short(to)];
        if (!a || !b || a === b) return a || b;
        return `${a} ~ ${sameDay(from, to) ? write(to, (p) => `${p.hour}:${p.minute}${tail()}`) : b}`;
      };
      const ago = (raw) => write(raw, (_p, _y, ms) => {
        const min = Math.floor(Math.max(0, Date.now() - ms) / 60000);
        if (min < 1) return tUi("방금 전", "just now");
        if (min < 60) return tUi(`${min}분 전`, `${min} min ago`);
        if (min < 1440) return tUi(`${Math.floor(min / 60)}시간 전`, `${Math.floor(min / 60)} h ago`);
        return tUi(`${Math.floor(min / 1440)}일 전`, `${Math.floor(min / 1440)} d ago`);
      });
      return { zone, parse, day, clock, short, exact, recent, span, ago };
    })();
