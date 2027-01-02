// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Which queries cost one database the most time, what they waited for, and how busy the server was then.
//! The database itself is never opened: its own query records reach the log workspace, and the rest is in Azure.

use super::backends::Part;
use super::free_query::rows_of;
use super::*;

const SHOWN: usize = 12;
const POSTGRES: &str = "/microsoft.dbforpostgresql/flexibleservers/";
const SQL: &str = "/microsoft.sql/servers/";
/// A part of the server that is so busy is named, in percent.
const BUSY: f64 = 80.0;

/// Names the records of the newer tables and of the older one for all kinds alike.
const POSTGRES_RUNS: &str = "union isfuzzy=true (PGSQLQueryStoreRuntime | where IsSystemQuery != true | project TimeGenerated, Id=QueryId, Kind=QueryType, Calls=toreal(Calls), Total=TotalExecDurationMs, Longest=MaxExecDurationMs, Rows=toreal(Rows), Hit=toreal(SharedBlksHit), Disk=toreal(SharedBlksRead), Temp=toreal(TempBlksWritten)), \
(AzureDiagnostics | where Category == 'PostgreSQLFlexQueryStoreRuntime' and tobool(column_ifexists('Is_system_query_b', bool(null))) != true | project TimeGenerated, Id=tostring(column_ifexists('Queryid_str_s', '')), Kind=tostring(column_ifexists('Query_type_s', '')), Calls=todouble(column_ifexists('Calls_d', 0.0)), Total=todouble(column_ifexists('Total_time_d', 0.0)), Longest=todouble(column_ifexists('Max_time_d', 0.0)), Rows=todouble(column_ifexists('Rows_d', 0.0)), Hit=todouble(column_ifexists('Shared_blks_hit_d', 0.0)), Disk=todouble(column_ifexists('Shared_blks_read_d', 0.0)), Temp=todouble(column_ifexists('Temp_blks_written_d', 0.0)))";
const POSTGRES_WAITS: &str = "union isfuzzy=true (PGSQLQueryStoreWaits | project Id=QueryId, Wait=strcat(EventType, ': ', Event), Times=toreal(Calls)), \
(AzureDiagnostics | where Category == 'PostgreSQLFlexQueryStoreWaitStats' | project Id=tostring(column_ifexists('Queryid_str_s', '')), Wait=strcat(column_ifexists('Event_type_s', ''), ': ', column_ifexists('Event_s', '')), Times=todouble(column_ifexists('Calls_d', 0.0))) | summarize Times=sum(Times) by Id, Wait | top 400 by Times desc";
const POSTGRES_TEXTS: &str = "union isfuzzy=true (PGSQLQueryStoreQueryText | project Id=QueryId, Text=QueryText), \
(AzureDiagnostics | where Category == 'PostgreSQLQueryStoreSqlText' | project Id=tostring(column_ifexists('Queryid_str_s', '')), Text=tostring(column_ifexists('QueryText_s', ''))) | where isnotempty(Text) | summarize Text=take_any(Text) by Id | take 500";
/// What the server wrote about waiting, and not about one query.
const POSTGRES_TROUBLE: &str = "union isfuzzy=true (PGSQLServerLogs | project TimeGenerated, Said=Message), (AzureDiagnostics | where Category == 'PostgreSQLLogs' | project TimeGenerated, Said=tostring(column_ifexists('Message', ''))) \
| extend What=case(Said has 'deadlock detected', 'deadlocks', Said has 'still waiting for', 'waits for a lock of more than one second', Said has 'due to statement timeout', 'queries ended by the statement timeout', Said has 'remaining connection slots' or Said has 'too many clients', 'connections refused because too many were open', Said has 'out of memory', 'queries without enough memory', '') \
| where isnotempty(What) | summarize Times=count(), First=min(TimeGenerated), Last=max(TimeGenerated) by What | order by Times desc";
const SQL_RUNS: &str = "union isfuzzy=true (AzureSQLQueryStoreRuntimeStatistics | project TimeGenerated, Id=query_hash, Kind='', Calls=toreal(count_executions), Total=duration / 1000.0, Longest=max_duration / 1000.0, Rows=toreal(rowcount), Cpu=cpu_time / 1000.0, Disk=toreal(num_physical_io_reads), Unfinished=iff(execution_type != 0, toreal(count_executions), 0.0)), \
(AzureDiagnostics | where Category == 'QueryStoreRuntimeStatistics' | project TimeGenerated, Id=tostring(column_ifexists('query_hash_s', '')), Kind='', Calls=todouble(column_ifexists('count_executions_d', 0.0)), Total=todouble(column_ifexists('duration_d', 0.0)) / 1000.0, Longest=todouble(column_ifexists('max_duration_d', 0.0)) / 1000.0, Rows=todouble(column_ifexists('rowcount_d', 0.0)), Cpu=todouble(column_ifexists('cpu_time_d', 0.0)) / 1000.0, Disk=todouble(column_ifexists('num_physical_io_reads_d', 0.0)), Unfinished=iff(todouble(column_ifexists('execution_type_d', 0.0)) != 0, todouble(column_ifexists('count_executions_d', 0.0)), 0.0))";
const SQL_WAITS: &str = "union isfuzzy=true (AzureSQLQueryStoreWaitStatistics | project Id=QueryHash, Wait=WaitCategory, Times=toreal(TotalQueryWaitTimeMs)), \
(AzureDiagnostics | where Category == 'QueryStoreWaitStatistics' | project Id=tostring(column_ifexists('query_hash_s', '')), Wait=tostring(column_ifexists('wait_category_s', '')), Times=todouble(column_ifexists('total_query_wait_time_ms_d', 0.0))) | where Wait !~ 'UNKNOWN' | summarize Times=sum(Times) by Id, Wait | top 400 by Times desc";

/// Metric, way to sum it up, and its name for a reader.
const POSTGRES_LOAD: [(&str, &str, &str); 4] = [("cpu_percent", "average", "processor %"), ("memory_percent", "average", "memory %"), ("disk_iops_consumed_percentage", "average", "disk operations %"), ("active_connections", "maximum", "open connections")];
const SQL_LOAD: [(&str, &str, &str); 6] = [("cpu_percent", "average", "processor %"), ("physical_data_read_percent", "average", "data reads %"), ("log_write_percent", "average", "log writes %"), ("workers_percent", "maximum", "workers %"), ("sessions_percent", "maximum", "sessions %"), ("deadlock", "total", "deadlocks")];

/// What one query cost in the span, and its mean time in the span before.
#[derive(Debug, Default, Clone, PartialEq)]
struct Cost {
    id: String,
    text: String,
    calls: f64,
    total: f64,
    longest: f64,
    rows: f64,
    /// Blocks read from the disk, and those found in the memory.
    disk: f64,
    hit: f64,
    temp: f64,
    cpu: f64,
    unfinished: f64,
    before: Option<f64>,
    waits: Vec<(String, f64)>,
}

fn amount(row: &Value, key: &str) -> f64 {
    row[key].as_f64().or_else(|| row[key].as_str()?.parse().ok()).filter(|n| n.is_finite()).unwrap_or(0.0)
}

fn word(row: &Value, key: &str) -> String {
    row[key].as_str().map_or_else(|| row[key].as_i64().map(|n| n.to_string()).unwrap_or_default(), String::from)
}

/// A query without the values that someone looked for: those can be names, addresses or numbers of customers.
fn without_values(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text.chars().peekable();
    let mut inside_word = false;
    while let Some(one) = rest.next() {
        match one {
            '\'' => {
                // Two quotes together are one quote of the text. A text that never ends is hidden to its end.
                // Only after E does a backslash hide the next quote. Anywhere else the text ends there.
                let before: Vec<char> = out.chars().rev().take(2).collect();
                let has_escapes = matches!(before.first(), Some('e' | 'E')) && !before.get(1).is_some_and(|c| c.is_alphanumeric() || *c == '_');
                while let Some(next) = rest.next() {
                    if next == '\\' && has_escapes {
                        rest.next();
                    } else if next == '\'' && rest.next_if_eq(&'\'').is_none() {
                        break;
                    }
                }
                out.push('?');
                inside_word = false;
            }
            '"' => {
                // A name between quotes can hold an apostrophe, which begins no text.
                out.push('"');
                for next in rest.by_ref() {
                    out.push(next);
                    if next == '"' { break; }
                }
                inside_word = false;
            }
            '$' if !inside_word => {
                let mut tag = String::new();
                while let Some(next) = rest.next_if(|c| c.is_alphanumeric() || *c == '_') {
                    tag.push(next);
                }
                if !tag.is_empty() && tag.chars().all(|c| c.is_ascii_digit()) {
                    // The place of a parameter.
                    out.push_str(&format!("${tag}"));
                } else if rest.next_if_eq(&'$').is_some() {
                    let end = format!("${tag}$");
                    let left: String = rest.collect();
                    let after = left.find(&end).map(|at| left[at + end.len()..].to_string()).unwrap_or_default();
                    return format!("{out}? {}", without_values(&after)).split_whitespace().collect::<Vec<_>>().join(" ");
                } else {
                    out.push_str(&format!("${tag}"));
                }
            }
            '-' if rest.peek() == Some(&'-') => while rest.next().is_some_and(|c| c != '\n') {},
            '/' if rest.peek() == Some(&'*') => {
                let mut last = ' ';
                rest.next();
                for next in rest.by_ref() {
                    if last == '*' && next == '/' { break; }
                    last = next;
                }
                out.push(' ');
            }
            c if c.is_ascii_digit() && !inside_word => {
                while rest.next_if(|c| c.is_ascii_alphanumeric() || *c == '.').is_some() {}
                out.push('?');
            }
            c => {
                inside_word = c.is_alphanumeric() || matches!(c, '_' | '@' | '#');
                out.push(c);
            }
        }
    }
    let plain = out.split_whitespace().collect::<Vec<_>>().join(" ");
    // A long list of values says nothing more than a short one.
    let mut short = plain.replace("?,?", "?, ?");
    while short.contains("?, ?, ?") {
        short = short.replace("?, ?, ?", "?, ?");
    }
    short
}

/// The text of each query, with its values hidden first. The usual cleaning of a log line drops the quotes, and then a
/// value would look like a name. It still runs over each part between two commas, so the query stays readable.
fn put_texts(answer: &Value, rows: &mut [Value]) {
    let table = &answer["tables"][0];
    let Some(at) = table["columns"].as_array().into_iter().flatten().position(|column| column["name"] == "Text") else { return };
    for (row, raw) in rows.iter_mut().zip(table["rows"].as_array().into_iter().flatten()) {
        let hidden = without_values(raw[at].as_str().unwrap_or(""));
        let clean = |part: &str| fdai_domain_core::telemetry_governance::redact_untrusted_log_payload(part.trim()).sanitized;
        row["Text"] = json!(hidden.split(';').map(|one| one.split(',').map(clean).collect::<Vec<_>>().join(", ")).collect::<Vec<_>>().join("; "));
    }
}

/// The costs of both spans in one row for each query, the most expensive first.
fn costs_of(rows: &[Value], waits: &[Value], texts: &[Value]) -> Vec<Cost> {
    let then: BTreeMap<String, f64> = rows.iter().filter(|row| !later(row) && amount(row, "Calls") > 0.0).map(|row| (word(row, "Id"), amount(row, "Total") / amount(row, "Calls"))).collect();
    let mut all: Vec<Cost> = rows.iter().filter(|row| later(row) && amount(row, "Calls") > 0.0).map(|row| {
        let id = word(row, "Id");
        let text = texts.iter().find(|text| word(text, "Id") == id).map(|text| without_values(&word(text, "Text"))).unwrap_or_default();
        let mut waited: Vec<(String, f64)> = waits.iter().filter(|wait| word(wait, "Id") == id && amount(wait, "Times") > 0.0).map(|wait| (word(wait, "Wait"), amount(wait, "Times"))).collect();
        waited.sort_by(|a, b| b.1.total_cmp(&a.1));
        Cost {
            text: if text.is_empty() { word(row, "Kind") } else { text },
            calls: amount(row, "Calls"), total: amount(row, "Total"), longest: amount(row, "Longest"), rows: amount(row, "Rows"), disk: amount(row, "Disk"), hit: amount(row, "Hit"),
            temp: amount(row, "Temp"), cpu: amount(row, "Cpu"), unfinished: amount(row, "Unfinished"), before: then.get(&id).copied(), waits: waited, id,
        }
    }).collect();
    all.sort_by(|a, b| b.total.total_cmp(&a.total));
    all
}

fn later(row: &Value) -> bool {
    row["Later"] == true || amount(row, "Later") == 1.0
}

impl Cost {
    fn mean(&self) -> f64 {
        self.total / self.calls.max(1.0)
    }

    /// `all` is the time of all recorded queries, and `hit` is known for PostgreSQL only.
    fn line(&self, all: f64, wait_unit: &str) -> String {
        let mut said = vec![format!("{} times, mean {} ms, longest {} ms, {} % of the recorded time", round(self.calls), round(self.mean()), round(self.longest), round(self.total / all.max(f64::MIN_POSITIVE) * 100.0))];
        match self.before {
            Some(before) if before > 0.0 && self.mean() >= before * 1.5 && self.mean() - before >= 10.0 => said.push(format!("SLOWER than in the span before: mean {} ms", round(before))),
            Some(before) => said.push(format!("mean in the span before {} ms", round(before))),
            None => said.push(String::from("not recorded in the span before")),
        }
        if self.cpu > 0.0 {
            said.push(format!("{} ms of the mean on the processor", round(self.cpu / self.calls)));
        }
        if self.unfinished > 0.0 {
            said.push(format!("{} ended by a timeout or an error", round(self.unfinished)));
        }
        let blocks = self.disk + self.hit;
        if blocks > 0.0 {
            said.push(format!("each time {} rows and {} blocks read, {} % of them from the disk", round(self.rows / self.calls), round(blocks / self.calls), round(self.disk / blocks * 100.0)));
        } else if self.disk > 0.0 {
            said.push(format!("each time {} rows and {} reads from the disk", round(self.rows / self.calls), round(self.disk / self.calls)));
        }
        if self.temp > 0.0 {
            said.push(format!("wrote {} blocks each time to temporary files, because the memory for sorting was too small", round(self.temp / self.calls)));
        }
        if !self.waits.is_empty() {
            said.push(format!("waited for {}", self.waits.iter().take(3).map(|(what, n)| format!("{what} ({} {wait_unit})", round(*n))).collect::<Vec<_>>().join(", ")));
        }
        let text: String = if self.text.is_empty() { String::from("text not recorded") } else { self.text.chars().take(600).collect() };
        format!("query {}: {text} | {}", self.id, said.join("; "))
    }
}

/// How busy the server was: the mean and the highest value with its time.
pub(super) fn load_line((_, kind, name): &(&str, &str, &str), parts: &[Part]) -> Option<String> {
    let points: Vec<&(String, f64)> = parts.iter().flat_map(|part| part.points.iter()).collect();
    let top = points.iter().max_by(|a, b| a.1.total_cmp(&b.1))?;
    if *kind == "total" {
        let sum = points.iter().map(|point| point.1).sum::<f64>();
        return (sum > 0.0).then(|| format!("{name}: {} in all, most at {} (Korean time)", round(sum), in_korea(&top.0)));
    }
    let mean = points.iter().map(|point| point.1).sum::<f64>() / points.len() as f64;
    let mark = if name.ends_with('%') && top.1 >= BUSY { "BUSY " } else { "" };
    Some(format!("{mark}{name}: mean {}, highest {} at {} (Korean time)", round(mean), round(top.1), in_korea(&top.0)))
}

/// The settings of PostgreSQL without which nothing is recorded, as sentences.
fn postgres_gaps(settings: &BTreeMap<String, String>) -> Vec<String> {
    let of = |key: &str| settings.get(key).map(|value| value.to_ascii_lowercase()).unwrap_or_default();
    let mut gaps = Vec::new();
    if of("pg_qs.query_capture_mode") == "none" {
        gaps.push(String::from("the server does not record its queries: pg_qs.query_capture_mode is none. Set it to top or all (never on a Burstable server, where it costs too much)"));
    }
    if of("pgms_wait_sampling.query_capture_mode") == "none" {
        gaps.push(String::from("what queries wait for is not recorded: pgms_wait_sampling.query_capture_mode is none"));
    }
    if of("pg_qs.emit_query_text") == "off" {
        gaps.push(String::from("the text of the queries does not reach the logs: pg_qs.emit_query_text is off. Until then a query id leads to its text in the view query_store.pg_query_store of the database azure_sys"));
    }
    if of("log_lock_waits") == "off" {
        gaps.push(String::from("long waits for a lock are not written to the log: log_lock_waits is off"));
    }
    gaps
}

/// The advice of Azure, in one line for each.
fn advice_of(answer: &Value) -> Vec<String> {
    let advisors = answer.as_array().or_else(|| answer["value"].as_array());
    advisors.into_iter().flatten().flat_map(|advisor| {
        let kind = advisor["name"].as_str().unwrap_or("").to_string();
        let actions = advisor["properties"]["recommendedActions"].as_array().cloned().unwrap_or_default();
        actions.into_iter().filter(|action| !matches!(action["properties"]["state"]["currentValue"].as_str(), Some("Success" | "Reverted" | "Ignored" | "Expired"))).filter_map(move |action| {
            let own = &action["properties"];
            let script = own["implementationDetails"]["script"].as_str().filter(|script| !script.is_empty());
            let said = script.or_else(|| own["recommendationReason"].as_str())?;
            Some(format!("ADVICE OF AZURE ({kind}): {}", without_values(said).chars().take(500).collect::<String>()))
        })
    }).take(8).collect()
}

/// The answer of `topQueries` of Azure SQL: the intervals of each query in one row. Its times are microseconds.
fn rows_of_top_queries(answer: &Value) -> Vec<Value> {
    answer["value"].as_array().into_iter().flatten().flat_map(|top| top["queries"].as_array().into_iter().flatten()).filter_map(|query| {
        let id = query["queryId"].as_str().map(String::from).or_else(|| query["queryId"].as_i64().map(|n| n.to_string()))?;
        let (mut calls, mut total, mut longest, mut cpu) = (0.0, 0.0, 0.0_f64, 0.0);
        for interval in query["intervals"].as_array().into_iter().flatten() {
            calls += amount(interval, "executionCount");
            for metric in interval["metrics"].as_array().into_iter().flatten() {
                let (sum, most) = (if metric["sum"].is_null() { amount(metric, "value") } else { amount(metric, "sum") } / 1000.0, amount(metric, "max") / 1000.0);
                match metric["name"].as_str().unwrap_or("").to_ascii_lowercase().as_str() {
                    "duration" => { total += sum; longest = longest.max(most); }
                    "cpu" => cpu += sum,
                    _ => {}
                }
            }
        }
        Some(json!({"Id": id, "Later": true, "Calls": calls, "Total": if total > 0.0 { total } else { cpu }, "Longest": longest, "Cpu": cpu}))
    }).collect()
}

impl Reader<'_> {
    async fn recorded(&self, place: &str, query: &str, from: &str, to: &str) -> Result<Vec<Value>, String> {
        crate::azure_log_observer::lines::query_one(place, query, from, to).await.map(|answer| {
            let mut rows = rows_of(&answer);
            put_texts(&answer, &mut rows);
            rows
        })
    }

    /// Whether the query records of a database are sent to a log workspace. `None`: this could not be read.
    async fn sends(&self, id: &str, category: &str) -> Option<bool> {
        let answer = self.get(&format!("{id}/providers/Microsoft.Insights/diagnosticSettings?api-version=2021-05-01-preview")).await.ok()?;
        let on = |log: &Value| log["enabled"] == true && (log["category"].as_str() == Some(category) || matches!(log["categoryGroup"].as_str(), Some("allLogs")));
        Some(answer["value"].as_array()?.iter().any(|setting| setting["properties"]["workspaceId"].is_string() && setting["properties"]["logs"].as_array().into_iter().flatten().any(on)))
    }

    pub(super) async fn slow_queries(&self, read: &Value) -> Result<Found, String> {
        let id = match self.one_target(read, &[POSTGRES, "/databases/"], "a PostgreSQL flexible server or an Azure SQL database").await {
            Ok(id) => id,
            Err(why) => self.only_database(read["target"].as_str().unwrap_or("")).await.ok_or(why)?,
        };
        checked_read(&json!({"kind": "query", "target": id}), self.scope)?;
        let hours = read["hours"].as_i64().unwrap_or(24);
        let low = id.to_ascii_lowercase();
        if low.contains(POSTGRES) {
            self.slow_postgres(&id, hours).await
        } else if low.contains(SQL) {
            self.slow_sql(&id, hours).await
        } else {
            Err(format!("{} is neither a PostgreSQL flexible server nor an Azure SQL database", last_part(&id)))
        }
    }

    /// The database of an Azure SQL server that holds only one.
    async fn only_database(&self, target: &str) -> Option<String> {
        let ids = self.real_ids(&[target]).await;
        let [server] = ids.iter().filter(|id| id.to_ascii_lowercase().contains(SQL)).collect::<Vec<_>>()[..] else { return None };
        let rows = self.fixed(&format!("resources | where type =~ 'microsoft.sql/servers/databases' and id startswith '{}/' and name != 'master' | project id | take 2", server.replace('\'', ""))).await.ok()?;
        if let [one] = rows.as_slice() { one["id"].as_str().map(String::from) } else { None }
    }

    /// The load of the server, and the two spans of the same length.
    async fn load(&self, id: &str, hours: i64, metrics: &[(&str, &str, &str)]) -> Vec<String> {
        let (from, to) = period(hours);
        let step = match hours { ..=6 => "PT5M", 7..=48 => "PT15M", _ => "PT1H" };
        let parts = futures_util::future::join_all(metrics.iter().map(|(metric, kind, _)| self.split(id, metric, kind, step, (&from, &to), ""))).await;
        parts.iter().zip(metrics).filter_map(|(parts, metric)| load_line(metric, parts.as_ref().ok()?)).collect()
    }

    async fn runs(&self, place: &str, table: &str, hours: i64) -> Result<Vec<Value>, String> {
        let ((start, to), (middle, _)) = (period(hours * 2), period(hours));
        let more = if table.contains("Cpu=") { "Cpu=sum(Cpu), Unfinished=sum(Unfinished)" } else { "Hit=sum(Hit), Temp=sum(Temp)" };
        self.recorded(place, &format!("{table} | where isnotempty(Id) and Calls > 0 | extend Later = TimeGenerated >= datetime({middle}) | summarize Kind=take_any(Kind), Calls=sum(Calls), Total=sum(Total), Longest=max(Longest), Rows=sum(Rows), Disk=sum(Disk), {more} by Id, Later | top 400 by Total desc"), &start, &to).await
    }

    fn list(found: &mut Found, costs: &[Cost], wait_unit: &str) {
        let all: f64 = costs.iter().map(|cost| cost.total).sum();
        found.lines.extend(costs.iter().take(SHOWN).map(|cost| cost.line(all, wait_unit)));
        if costs.len() > SHOWN {
            found.notes.push(format!("{} more queries took {} % of the recorded time together", costs.len() - SHOWN, round(costs[SHOWN..].iter().map(|cost| cost.total).sum::<f64>() / all.max(f64::MIN_POSITIVE) * 100.0)));
        }
    }

    async fn slow_postgres(&self, id: &str, hours: i64) -> Result<Found, String> {
        let configured = format!("{id}/configurations?api-version=2022-12-01");
        let advisors = format!("{id}/advisors?api-version=2022-01-20-preview&$expand=recommendedActions");
        let (from, to) = period(hours);
        let (runs, waits, texts, trouble, load, settings, sends, advice) = tokio::join!(
            self.runs(id, POSTGRES_RUNS, hours), self.recorded(id, POSTGRES_WAITS, &from, &to), self.recorded(id, POSTGRES_TEXTS, &from, &to), self.recorded(id, POSTGRES_TROUBLE, &from, &to),
            self.load(id, hours, &POSTGRES_LOAD),
            self.pages(&configured),
            self.sends(id, "PostgreSQLFlexQueryStoreRuntime"),
            self.get(&advisors),
        );
        let mut found = Found::default();
        found.lines.push(format!("{} in the last {hours} hours", last_part(id)));
        found.lines.extend(load);
        for row in trouble.unwrap_or_default() {
            let at = |key: &str| row[key].as_str().and_then(|at| at.get(..16)).map(in_korea).unwrap_or_default();
            found.lines.push(format!("the server log holds {} {}, from {} to {} (Korean time)", round(amount(&row, "Times")), word(&row, "What"), at("First"), at("Last")));
        }
        let costs = match runs {
            Ok(rows) => costs_of(&rows, &waits.unwrap_or_default(), &texts.unwrap_or_default()),
            Err(why) => { found.notes.push(format!("the recorded queries could not be read: {}", plain_error(&why, ""))); Vec::new() }
        };
        Self::list(&mut found, &costs, "times seen");
        found.lines.extend(advice.as_ref().map(advice_of).unwrap_or_default());
        let settings: BTreeMap<String, String> = settings.unwrap_or_default().iter().map(|one| (word(one, "name"), word(&one["properties"], "value"))).collect();
        found.notes.extend(postgres_gaps(&settings));
        if costs.is_empty() {
            found.notes.push(String::from(match sends {
                Some(false) => "no query records are sent to a log workspace. The diagnostic setting of the server needs the categories PostgreSQLFlexQueryStoreRuntime, PostgreSQLFlexQueryStoreWaitStats and PostgreSQLLogs",
                _ => "no query was recorded in this time. After the setting is switched on it takes about 15 to 30 minutes until the first records arrive",
            }));
        }
        found.total = found.lines.len();
        Ok(found)
    }

    async fn slow_sql(&self, id: &str, hours: i64) -> Result<Found, String> {
        let advisors = format!("{id}/advisors?api-version=2026-11-01-preview&$expand=recommendedActions");
        let (from, to) = period(hours);
        let top = format!("{id}/topQueries?api-version=2026-11-01-preview&numberOfTopQueries=10&metricType=duration&observationStartTime={}&observationEndTime={}", in_url(&from), in_url(&to));
        let (runs, waits, load, sends, advice) = tokio::join!(
            self.runs(id, SQL_RUNS, hours), self.recorded(id, SQL_WAITS, &from, &to),
            self.load(id, hours, &SQL_LOAD),
            self.sends(id, "QueryStoreRuntimeStatistics"),
            self.get(&advisors),
        );
        let mut found = Found::default();
        found.lines.push(format!("{} in the last {hours} hours", last_part(id)));
        found.lines.extend(load);
        let mut costs = match runs {
            Ok(rows) => costs_of(&rows, &waits.unwrap_or_default(), &[]),
            Err(why) => { found.notes.push(format!("the recorded queries could not be read: {}", plain_error(&why, ""))); Vec::new() }
        };
        if costs.is_empty() {
            // Azure keeps the most expensive queries also without a log workspace.
            costs = self.get(&top).await.map(|answer| costs_of(&rows_of_top_queries(&answer), &[], &[])).unwrap_or_default();
        }
        Self::list(&mut found, &costs, "ms");
        found.lines.extend(advice.as_ref().map(advice_of).unwrap_or_default());
        if costs.is_empty() {
            found.notes.push(String::from("no query was recorded in this time"));
        } else {
            found.notes.push(String::from("Azure gives no text of the queries to a reader. In the database, sys.query_store_query and sys.query_store_query_text lead from the hash or id to the text"));
        }
        if sends == Some(false) {
            found.notes.push(String::from("the query records are not sent to a log workspace, so waits and the span before are missing. The diagnostic setting of the database needs the categories QueryStoreRuntimeStatistics and QueryStoreWaitStatistics"));
        }
        found.total = found.lines.len();
        Ok(found)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_value_is_hidden_before_the_quotes_around_it_are_gone() {
        let answer = json!({"tables": [{"columns": [{"name": "Id"}, {"name": "Text"}], "rows": [["1", "select a,b from t where name='kim' and n>7; commit"], ["2", null]]}]});
        let mut rows = rows_of(&answer);
        put_texts(&answer, &mut rows);
        let text = rows[0]["Text"].as_str().unwrap();
        assert!(!text.contains("kim") && !text.contains('7') && text.starts_with("select a, b from t where name=") && text.ends_with("; commit"), "{text}");
        assert_eq!(rows[1]["Text"], "");
    }

    #[test]
    fn a_query_is_shown_without_what_someone_looked_for() {
        for (text, shown) in [
            ("select * from t1 where name = 'O''Brien' and id = 42", "select * from t1 where name = ? and id = ?"),
            ("select  a\n from b where c in (1,2, 3, 4) and d = $1", "select a from b where c in (?, ?) and d = $1"),
            ("select 1 -- key 77\n from x /* 'secret' */ limit 5", "select ? from x limit ?"),
            ("do $x$ begin perform 'secret'; end $x$ select 7", "do ? select ?"),
            ("select E'it\\'s secret' , 0x1F from orders_2026", "select E? , ? from orders_2026"),
            ("select 'never ends secret", "select ?"),
            ("select 'C:\\' , 'secret' from x", "select ? , ? from x"),
            ("select \"it's\" from x where a = 'secret'", "select \"it's\" from x where a = ?"),
            ("select \"2026 sales\" from \"b\" where c = 7", "select \"2026 sales\" from \"b\" where c = ?"),
        ] {
            assert_eq!(without_values(text), shown);
        }
    }

    #[test]
    fn the_most_expensive_query_comes_first_with_its_waits_and_the_time_before() {
        let run = |id: &str, later: bool, calls: f64, total: f64| json!({"Id": id, "Kind": "select", "Later": later, "Calls": calls, "Total": total, "Longest": 900.0, "Rows": calls, "Disk": 300.0, "Hit": 100.0, "Temp": 0.0});
        let rows = [run("1", true, 10.0, 1_000.0), run("2", true, 30.0, 3_000.0), run("2", false, 10.0, 100.0), run("3", false, 5.0, 9_000.0)];
        let costs = costs_of(&rows, &[json!({"Id": "2", "Wait": "IO: DataFileRead", "Times": 4}), json!({"Id": "2", "Wait": "Lock: tuple", "Times": 9.0})], &[json!({"Id": "2", "Text": "select 5"})]);
        assert_eq!(costs.iter().map(|cost| cost.id.as_str()).collect::<Vec<_>>(), ["2", "1"]);
        assert_eq!(costs[0].line(4_000.0, "times seen"), "query 2: select ? | 30 times, mean 100 ms, longest 900 ms, 75 % of the recorded time; SLOWER than in the span before: mean 10 ms; each time 1 rows and 13.333 blocks read, 75 % of them from the disk; waited for Lock: tuple (9 times seen), IO: DataFileRead (4 times seen)");
        assert!(costs[1].line(4_000.0, "ms").contains("not recorded in the span before"));
    }

    #[test]
    fn a_busy_part_of_the_server_is_marked_and_no_deadlock_is_no_line() {
        let parts = |values: &[f64]| vec![Part { of: BTreeMap::new(), points: values.iter().map(|n| (String::from("2027-01-02T01:00"), *n)).collect() }];
        assert_eq!(load_line(&POSTGRES_LOAD[0], &parts(&[10.0, 90.0])).as_deref(), Some("BUSY processor %: mean 50, highest 90 at 01-02 10:00 (Korean time)"));
        assert_eq!(load_line(&SQL_LOAD[5], &parts(&[0.0, 0.0])), None);
        assert_eq!(load_line(&SQL_LOAD[5], &parts(&[1.0, 2.0])).as_deref(), Some("deadlocks: 3 in all, most at 01-02 10:00 (Korean time)"));
    }

    #[test]
    fn a_missing_setting_is_named_and_a_present_one_is_not() {
        let set = |on: bool| BTreeMap::from([("pg_qs.query_capture_mode", if on { "TOP" } else { "NONE" }), ("pgms_wait_sampling.query_capture_mode", if on { "all" } else { "none" }), ("pg_qs.emit_query_text", if on { "on" } else { "off" }), ("log_lock_waits", if on { "on" } else { "off" })].map(|(key, value)| (key.to_string(), value.to_string())));
        assert_eq!(postgres_gaps(&set(true)), Vec::<String>::new());
        assert_eq!(postgres_gaps(&set(false)).len(), 4);
        // Settings that could not be read are not called off.
        assert!(postgres_gaps(&BTreeMap::new()).is_empty());
    }

    #[test]
    fn the_answers_of_azure_sql_become_the_same_rows() {
        let metric = |name: &str, sum: f64, max: f64| json!({"name": name, "sum": sum, "max": max});
        let answer = json!({"value": [{"queries": [{"queryId": "17", "intervals": [
            {"executionCount": 4, "metrics": [metric("duration", 8_000.0, 5_000.0), metric("cpu", 4_000.0, 3_000.0)]}, {"executionCount": 1, "metrics": [metric("duration", 2_000.0, 2_000.0)]},
        ]}]}, {"queries": []}]});
        let costs = costs_of(&rows_of_top_queries(&answer), &[], &[]);
        assert_eq!((costs.len(), costs[0].calls, costs[0].total, costs[0].longest, costs[0].cpu), (1, 5.0, 10.0, 5.0, 4.0));
        let advice = json!([{"name": "CreateIndex", "properties": {"recommendedActions": [
            {"properties": {"state": {"currentValue": "Active"}, "implementationDetails": {"script": "CREATE INDEX nci ON dbo.orders (customer)"}}}, {"properties": {"state": {"currentValue": "Success"}, "implementationDetails": {"script": "x"}}},
        ]}}, {"name": "DropIndex", "properties": {"recommendationsStatus": "DbTooYoung", "recommendedActions": []}}]);
        assert_eq!(advice_of(&advice), ["ADVICE OF AZURE (CreateIndex): CREATE INDEX nci ON dbo.orders (customer)"]);
    }
}
