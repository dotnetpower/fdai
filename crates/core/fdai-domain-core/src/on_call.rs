// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Who takes care of alerts at a given time.
//!
//! People take turns of one day or one week in the order of the list. Somebody can stand in for a while,
//! which goes before the turns. Without a saved schedule nobody is on call, and alerts go only to the
//! channels. The Console writes the schedule and Core reads it.

use serde::{Deserialize, Serialize};

pub const ON_CALL_KEY: &str = "settings:on-call:v1";
const DAY: i64 = 86_400;
pub const MOST_PEOPLE: usize = 30;
const MOST_STAND_INS: usize = 50;
const LONGEST_STAND_IN: i64 = 366 * DAY;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Person {
    pub name: String,
    pub mail: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StandIn {
    pub from: i64,
    pub until: i64,
    pub person: Person,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OnCall {
    pub people: Vec<Person>,
    /// 1 for a turn of a day, 7 for a week.
    pub every_days: i64,
    /// When the first turn of the first person begins, in seconds. Every turn changes at this time of day.
    pub start: i64,
    #[serde(default)]
    pub stand_ins: Vec<StandIn>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Turn {
    pub person: Person,
    pub from: i64,
    pub until: i64,
    pub stands_in: bool,
}

fn is_named(person: &Person) -> bool {
    let is_short = |text: &str, most: usize| !text.trim().is_empty() && text.chars().count() <= most && !text.chars().any(char::is_control);
    is_short(&person.name, 80) && is_short(&person.mail, 254)
}

impl OnCall {
    /// Whether this can be saved. The caller checks the form of the addresses.
    pub fn check(&self) -> Result<(), &'static str> {
        if self.people.is_empty() || self.people.len() > MOST_PEOPLE || !self.persons().all(is_named) {
            return Err("invalid_people");
        }
        let mails: std::collections::BTreeSet<String> = self.people.iter().map(|one| one.mail.to_lowercase()).collect();
        if mails.len() != self.people.len() {
            return Err("person_twice");
        }
        if ![1, 7].contains(&self.every_days) || self.start <= 0 || self.start > 1 << 40 {
            return Err("invalid_turn");
        }
        let is_period = |one: &StandIn| 0 < one.from && one.from < one.until && one.until - one.from <= LONGEST_STAND_IN;
        if self.stand_ins.len() > MOST_STAND_INS || !self.stand_ins.iter().all(is_period) {
            return Err("invalid_stand_in");
        }
        Ok(())
    }

    /// Everybody in it, also the people who only stand in.
    pub fn persons(&self) -> impl Iterator<Item = &Person> {
        self.people.iter().chain(self.stand_ins.iter().map(|one| &one.person))
    }

    /// Who is on call at this time, and until when. The stand-in that was added last goes first.
    /// Before the first turn nobody is on call.
    #[must_use]
    pub fn at(&self, now: i64) -> Option<Turn> {
        let long = self.every_days.max(1) * DAY;
        // Another stand-in that begins later ends this one or this turn.
        let next = self.stand_ins.iter().map(|one| one.from).filter(|from| *from > now).min().unwrap_or(i64::MAX);
        if let Some(one) = self.stand_ins.iter().rev().find(|one| one.from <= now && now < one.until) {
            return Some(Turn { person: one.person.clone(), from: one.from, until: one.until.min(next), stands_in: true });
        }
        if now < self.start || self.people.is_empty() {
            return None;
        }
        let turn = (now - self.start) / long;
        let person = self.people.get(usize::try_from(turn).ok()? % self.people.len())?.clone();
        let from = self.start + turn * long;
        Some(Turn { person, from, until: (from + long).min(next), stands_in: false })
    }

    /// The turn at this time and the ones after it. A turn that goes on is listed once.
    #[must_use]
    pub fn from_now(&self, now: i64, most: usize) -> Vec<Turn> {
        let mut found: Vec<Turn> = Vec::new();
        let (mut at, mut found_any) = (now, false);
        // Every step passes one boundary, and the same person can cross several.
        for _ in 0..(most + 2 * MOST_STAND_INS) {
            let Some(turn) = self.at(at) else {
                let starts = self.stand_ins.iter().map(|one| one.from).chain([self.start]);
                match starts.filter(|from| *from > at).min() {
                    Some(from) => at = from,
                    None => break,
                }
                continue;
            };
            let goes_on = found.last_mut().filter(|last| last.until == at && last.person == turn.person && last.stands_in == turn.stands_in);
            let from = if found_any { at } else { turn.from };
            at = turn.until;
            if let Some(last) = goes_on {
                last.until = turn.until;
            } else if found.len() == most {
                break;
            } else {
                found.push(Turn { from, ..turn });
                found_any = true;
            }
        }
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn person(name: &str) -> Person {
        Person { name: name.into(), mail: format!("{name}@example.com") }
    }

    fn weekly(people: &[&str], stand_ins: &[(i64, i64, &str)]) -> OnCall {
        OnCall {
            people: people.iter().map(|name| person(name)).collect(),
            every_days: 7,
            start: 10 * DAY,
            stand_ins: stand_ins.iter().map(|(from, until, name)| StandIn { from: from * DAY, until: until * DAY, person: person(name) }).collect(),
        }
    }

    fn names(schedule: &OnCall, now: i64, most: usize) -> Vec<(String, i64, i64)> {
        schedule.from_now(now * DAY, most).into_iter().map(|turn| (turn.person.name, turn.from / DAY, turn.until / DAY)).collect()
    }

    #[test]
    fn people_take_turns_in_order_and_begin_again() {
        let schedule = weekly(&["a", "b"], &[]);
        assert_eq!(schedule.at(10 * DAY - 1), None);
        let who = |day: i64| schedule.at(day * DAY).map(|turn| (turn.person.name, turn.until / DAY));
        assert_eq!([10, 16, 17, 24].map(who), [("a", 17), ("a", 17), ("b", 24), ("a", 31)].map(|(name, until)| Some((name.to_string(), until))));
        assert_eq!(names(&schedule, 18, 2), [("b".to_string(), 17, 24), ("a".to_string(), 24, 31)]);
        // Before the first turn the list begins with it.
        assert_eq!(names(&schedule, 1, 1), [("a".to_string(), 10, 17)]);
    }

    #[test]
    fn somebody_who_stands_in_goes_first_and_the_turn_goes_on_afterwards() {
        let schedule = weekly(&["a", "b"], &[(12, 14, "c"), (13, 15, "d")]);
        let row = |name: &str, from, until| (name.to_string(), from, until);
        assert_eq!(names(&schedule, 10, 5), [row("a", 10, 12), row("c", 12, 13), row("d", 13, 15), row("a", 15, 17), row("b", 17, 24)]);
        // One person has one turn without an end.
        assert_eq!(names(&weekly(&["a"], &[]), 10, 3).len(), 1);
    }

    #[test]
    fn a_schedule_that_makes_no_sense_is_refused() {
        let good = weekly(&["a", "b"], &[(12, 14, "c")]);
        assert_eq!(good.check(), Ok(()));
        assert_eq!(weekly(&[], &[]).check(), Err("invalid_people"));
        assert_eq!(weekly(&["a", "A"], &[]).check(), Err("person_twice"));
        assert_eq!(weekly(&["a\nb"], &[]).check(), Err("invalid_people"));
        assert_eq!(weekly(&["a"], &[(14, 12, "c")]).check(), Err("invalid_stand_in"));
        assert_eq!(OnCall { every_days: 3, ..good }.check(), Err("invalid_turn"));
    }
}
