// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! A small Python program that a schedule runs on a Linux machine.
//!
//! The content of a task never changes: its reference holds the hash of everything in it. The
//! executor compares that hash again right before the task runs.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

pub const ACTION: &str = "tool.run-python-on-vm";
/// The executor waits half an hour for a change, so a task must end before that.
const TIMEOUT_S: std::ops::RangeInclusive<u64> = 10..=1500;
const MAX_FILES: usize = 16;
const MAX_BYTES: usize = 64 * 1024;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PythonTask {
    pub task_id: String,
    pub version: String,
    /// The file that starts the task.
    pub entrypoint: String,
    /// Relative path to content.
    pub files: BTreeMap<String, String>,
    pub timeout_seconds: u64,
}

fn made_of(text: &str, max: usize, extra: &str) -> bool {
    !text.is_empty()
        && text.len() <= max
        && text.chars().all(|c| c.is_ascii_alphanumeric() || extra.contains(c))
}

/// A path that stays inside the folder of the task and needs no quoting in a shell.
fn is_path(path: &str) -> bool {
    made_of(path, 200, "_-./")
        && path.split('/').all(|part| !part.is_empty() && !part.starts_with(['.', '-']))
}

impl PythonTask {
    /// # Errors
    /// Returns a stable code that says what is wrong with the task.
    pub fn check(&self) -> Result<(), &'static str> {
        if !made_of(&self.task_id, 80, "_.-")
            || !self.task_id.starts_with(|c: char| c.is_ascii_lowercase())
            || self.task_id.chars().any(|c| c.is_ascii_uppercase())
        {
            return Err("task_id_invalid");
        }
        if !made_of(&self.version, 64, "_.-") {
            return Err("version_invalid");
        }
        if self.files.is_empty() || self.files.len() > MAX_FILES {
            return Err("a_task_has_1_to_16_files");
        }
        if !self.files.keys().all(|path| is_path(path)) {
            return Err("file_path_invalid");
        }
        if self.files.values().map(String::len).sum::<usize>() > MAX_BYTES {
            return Err("a_task_has_at_most_64_kib");
        }
        if !self.entrypoint.ends_with(".py") || !self.files.contains_key(&self.entrypoint) {
            return Err("entrypoint_is_not_a_python_file_of_the_task");
        }
        if !TIMEOUT_S.contains(&self.timeout_seconds) {
            return Err("timeout_must_be_10_to_1500_seconds");
        }
        Ok(())
    }

    /// The text to hash. It is the same for the same content, however the task was stored.
    #[must_use]
    pub fn canonical(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }

    #[must_use]
    pub fn reference(&self, sha256: &str) -> String {
        format!("python-task:{}@{}#{sha256}", self.task_id, self.version)
    }

    /// A shell script with a fixed form. It runs the task as `nobody` in a new folder, ends it
    /// after its time, and removes the folder. Paths are checked, and contents are encoded.
    #[must_use]
    pub fn script(&self, encode: impl Fn(&str) -> String) -> String {
        let mut script = String::from(
            "set -eu\ndir=$(mktemp -d /tmp/fdai-task-XXXXXXXX)\ntrap 'cd /; rm -rf \"$dir\"' EXIT\n",
        );
        for (path, content) in &self.files {
            if let Some((folder, _)) = path.rsplit_once('/') {
                script.push_str(&format!("mkdir -p \"$dir/{folder}\"\n"));
            }
            script.push_str(&format!(
                "printf %s '{}' | base64 -d > \"$dir/{path}\"\n",
                encode(content)
            ));
        }
        script.push_str(&format!(
            "chown -R nobody \"$dir\"\ncd \"$dir\"\n\
             runuser -u nobody -- timeout --kill-after=10 {} python3 -sE \"$dir/{}\"\n",
            self.timeout_seconds, self.entrypoint
        ));
        script
    }
}

/// Reads `python-task:<id>@<version>#<sha256>`. Returns the readable part.
#[must_use]
pub fn name_of(reference: &str) -> Option<&str> {
    let (name, hash) = reference.strip_prefix("python-task:")?.split_once('#')?;
    let (id, version) = name.split_once('@')?;
    let valid = made_of(id, 80, "_.-")
        && made_of(version, 64, "_.-")
        && hash.len() == 64
        && hash.chars().all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c));
    valid.then_some(name)
}

/// Whether a machine can run a task now, read from its instance view.
///
/// # Errors
/// Returns a stable code that says what is missing.
pub fn machine_is_ready(machine: &Value) -> Result<(), &'static str> {
    let properties = &machine["properties"];
    if properties["storageProfile"]["osDisk"]["osType"] != "Linux" {
        return Err("the_machine_is_not_linux");
    }
    let shows = |statuses: &Value, code: &str| {
        statuses.as_array().into_iter().flatten().any(|status| status["code"] == code)
    };
    let view = &properties["instanceView"];
    if !shows(&view["statuses"], "PowerState/running") {
        return Err("the_machine_does_not_run");
    }
    if !shows(&view["vmAgent"]["statuses"], "ProvisioningState/succeeded") {
        return Err("the_machine_agent_is_not_ready");
    }
    Ok(())
}

const MINUTES_PER_YEAR: i64 = 366 * 1440;

/// A schedule with five fields: minute, hour, day of the month, month, and day of the week. UTC.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cron {
    minutes: u64,
    hours: u64,
    days: u64,
    months: u64,
    weekdays: u64,
    either_day: bool,
}

/// Reads one field into a set of numbers.
fn field(text: &str, min: u32, max: u32) -> Option<u64> {
    let number = |text: &str| {
        made_of(text, 2, "").then(|| text.parse::<u32>().ok())?.filter(|n| (min..=max).contains(n))
    };
    let mut set = 0u64;
    for part in text.split(',') {
        let (range, step) = match part.split_once('/') {
            Some((range, step)) => (range, step.parse::<usize>().ok().filter(|s| (1..=59).contains(s))?),
            None => (part, 1),
        };
        let (first, last) = match range.split_once('-') {
            _ if range == "*" => (min, max),
            Some((first, last)) => (number(first)?, number(last)?),
            // A step without a range has no clear meaning.
            None if step > 1 => return None,
            None => (number(range)?, number(range)?),
        };
        if first > last {
            return None;
        }
        (first..=last).step_by(step).for_each(|n| set |= 1 << n);
    }
    Some(set)
}

impl Cron {
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let fields: Vec<&str> = text.split_whitespace().collect();
        let [minute, hour, day, month, weekday] = fields[..] else {
            return None;
        };
        let weekdays = field(weekday, 0, 7)?;
        Some(Self {
            minutes: field(minute, 0, 59)?,
            hours: field(hour, 0, 23)?,
            days: field(day, 1, 31)?,
            months: field(month, 1, 12)?,
            // Sunday is 0 and 7.
            weekdays: weekdays | (weekdays >> 7 & 1),
            either_day: day != "*" && weekday != "*",
        })
    }

    fn matches(&self, minute: i64) -> bool {
        let has = |set: u64, n: i64| set >> n & 1 == 1;
        let day = minute.div_euclid(1440);
        // The civil date of a day number. See "days from civil" by Howard Hinnant.
        let shifted = day + 719_468;
        let of_era = shifted.rem_euclid(146_097);
        let year = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
        let of_year = of_era - (365 * year + year / 4 - year / 100);
        let index = (5 * of_year + 2) / 153;
        let date = of_year - (153 * index + 2) / 5 + 1;
        let month = if index < 10 { index + 3 } else { index - 9 };
        let (date, weekday) = (has(self.days, date), has(self.weekdays, (day + 4).rem_euclid(7)));
        // When both are given, either one is enough. This is how cron always worked.
        let on_day = if self.either_day { date || weekday } else { date && weekday };
        on_day
            && has(self.minutes, minute.rem_euclid(60))
            && has(self.hours, minute.rem_euclid(1440) / 60)
            && has(self.months, month)
    }

    /// The latest planned minute after `since_s` and up to `now_s`. Several missed times count
    /// once, and a time that was missed more than a day ago does not count.
    #[must_use]
    pub fn due(&self, since_s: i64, now_s: i64) -> Option<i64> {
        let now = now_s.div_euclid(60);
        let first = since_s.div_euclid(60).max(now - 1440) + 1;
        (first..=now).rev().find(|minute| self.matches(*minute)).map(|minute| minute * 60)
    }

    /// The last planned time up to `now_s`, however long ago it was, within one leap year.
    #[must_use]
    pub fn last_until(&self, now_s: i64) -> Option<i64> {
        let now = now_s.div_euclid(60);
        (now - MINUTES_PER_YEAR..=now)
            .rev()
            .find(|minute| self.matches(*minute))
            .map(|minute| minute * 60)
    }

    /// The first planned time after `now_s`, within one leap year.
    #[must_use]
    pub fn next_after(&self, now_s: i64) -> Option<i64> {
        let now = now_s.div_euclid(60);
        (now + 1..=now + MINUTES_PER_YEAR)
            .find(|minute| self.matches(*minute))
            .map(|minute| minute * 60)
    }
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;
    use serde_json::json;

    fn task(path: &str) -> PythonTask {
        PythonTask {
            task_id: "gpu.check".into(),
            version: "1.0.0".into(),
            entrypoint: path.into(),
            files: BTreeMap::from([(path.to_string(), String::from("print('hi')"))]),
            timeout_seconds: 60,
        }
    }

    #[test]
    fn a_task_stays_in_its_folder_and_within_its_limits() {
        assert_eq!(task("lib/main.py").check(), Ok(()));
        for path in ["../x.py", "/x.py", "a//x.py", ".x.py", "a b.py", "$(id).py", "a'.py", "-x.py"] {
            assert_eq!(task(path).check(), Err("file_path_invalid"), "{path}");
        }
        assert!(task("main.sh").check().is_err());
        assert!(PythonTask { timeout_seconds: 1501, ..task("m.py") }.check().is_err());
        assert!(PythonTask { task_id: "Gpu".into(), ..task("m.py") }.check().is_err());
        let large = BTreeMap::from([(String::from("m.py"), "x".repeat(MAX_BYTES + 1))]);
        assert_eq!(PythonTask { files: large, ..task("m.py") }.check(), Err("a_task_has_at_most_64_kib"));
    }

    #[test]
    fn a_reference_names_the_task_and_its_hash() {
        let reference = task("m.py").reference(&"a".repeat(64));
        assert_eq!(name_of(&reference), Some("gpu.check@1.0.0"));
        assert_eq!(name_of("python-task:gpu.check@1.0.0#abc"), None);
        assert_eq!(name_of(&reference.replace("gpu", "g/u")), None);
        let stored: PythonTask =
            serde_json::from_str(&serde_json::to_string_pretty(&task("m.py")).expect("json")).expect("task");
        assert_eq!(stored.canonical(), task("m.py").canonical());
    }

    #[test]
    fn a_script_encodes_the_content_and_never_runs_as_root() {
        let script = task("lib/main.py").script(|content| format!("<{}>", content.len()));
        assert!(script.contains("printf %s '<11>' | base64 -d > \"$dir/lib/main.py\""));
        assert!(script.ends_with(
            "runuser -u nobody -- timeout --kill-after=10 60 python3 -sE \"$dir/lib/main.py\"\n"
        ));
    }

    #[test]
    fn a_machine_must_run_linux_with_a_ready_agent() {
        let machine = |os: &str, power: &str, agent: &str| {
            json!({"properties": {"storageProfile": {"osDisk": {"osType": os}}, "instanceView": {
                "statuses": [{"code": power}], "vmAgent": {"statuses": [{"code": agent}]}}}})
        };
        let ready = "ProvisioningState/succeeded";
        assert_eq!(machine_is_ready(&machine("Linux", "PowerState/running", ready)), Ok(()));
        assert!(machine_is_ready(&machine("Windows", "PowerState/running", ready)).is_err());
        assert!(machine_is_ready(&machine("Linux", "PowerState/deallocated", ready)).is_err());
        assert!(machine_is_ready(&machine("Linux", "PowerState/running", "other")).is_err());
    }

    #[test]
    fn a_schedule_finds_the_planned_times_around_a_moment() {
        let day = 1_798_156_800;
        let cron = |text: &str| Cron::parse(text).expect(text);
        let nightly = cron("0 20 * * *");
        assert_eq!(nightly.last_until(day), Some(day - 4 * 3_600));
        assert_eq!(nightly.next_after(day), Some(day + 20 * 3_600));
        // At the planned time itself, that time has come and the next one is a day later.
        let planned = day + 20 * 3_600;
        assert_eq!(nightly.last_until(planned), Some(planned));
        assert_eq!(nightly.next_after(planned), Some(planned + 86_400));
        assert_eq!(cron("0 0 * * 4").last_until(day), Some(day - 86_400));
        assert_eq!(cron("0 0 1 1 *").next_after(day), Some(day + 7 * 86_400));
        assert_eq!(cron("0 0 31 2 *").next_after(day), None, "a date that never comes");
    }

    #[test]
    fn a_schedule_finds_its_latest_missed_time_once() {
        // 2026-12-25 is a Friday. 1798156800 is its midnight.
        let day = 1_798_156_800;
        let at = |text: &str, since: i64, now: i64| {
            Cron::parse(text).expect(text).due(day + since, day + now).map(|due| due - day)
        };
        assert_eq!(at("30 2 * * *", 0, 9000), Some(9000));
        assert_eq!(at("30 2 * * *", 9000, 80_000), None);
        assert_eq!(at("*/15 * * * *", 0, 3_700), Some(3_600));
        assert_eq!(at("0 1 25 12 *", 0, 4_000), Some(3_600));
        assert_eq!(at("0 1 * * 5", 0, 4_000), Some(3_600));
        assert_eq!(at("0 1 24 * *", 0, 4_000), None);
        assert_eq!(at("0 1 24 * 5", 0, 4_000), Some(3_600), "one of the two days is enough");
        assert_eq!(at("0 1 * * 0,7", 0, 4_000), None);
        for text in ["", "* * * *", "60 * * * *", "5/2 * * * *", "9-3 * * * *", "* * 0 * *", "a * * * *", "* * * * mon"] {
            assert_eq!(Cron::parse(text), None, "{text}");
        }
    }
}
