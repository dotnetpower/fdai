// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The error lines of applications, for one question of an operator. The query is fixed. Only names and
//! the period come from the request, and both are checked before they reach it.

use super::*;
use fdai_http_runtime::axum::{http::HeaderMap, response::Response, Json};
use fdai_http_runtime::serde::Deserialize;

const MAX_NAMES: usize = 10;
const MAX_GROUPS_READ: usize = 1000;
/// Each further workspace makes a query slower to start. Measured for 32 workspaces: 10 to 16 seconds in
/// one query, 8 seconds one by one, and 5 seconds in four queries at a time.
const WORKSPACES_OF_A_QUERY: usize = 8;
/// Azure runs five queries of one identity at a time and lets the others wait, also those that nobody
/// waits for any more. The regular collection takes some of them, too.
static QUERIES: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(4);
const MAX_GROUPS: usize = 30;
const MAX_EXAMPLE_CHARS: usize = 300;
/// The Console waits six seconds for the lines alone.
const DEADLINE: Duration = Duration::from_millis(5_200);
/// A look into Azure has more time, and a query over all workspaces needs it.
const DEADLINE_OF_A_LOOK: Duration = Duration::from_secs(17);

#[derive(Debug, Deserialize)]
#[serde(crate = "fdai_http_runtime::serde", deny_unknown_fields)]
pub(super) struct LinesRequest {
    #[serde(default)]
    names: Vec<String>,
    from: String,
    to: String,
    /// `errors` (also when empty), `events`, `volume` or `sources`.
    #[serde(default)]
    what: String,
}

fn is_name(raw: &str) -> bool {
    (2..=128).contains(&raw.len()) && raw.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

/// `2026-12-28T01:02:03Z` and nothing else.
fn is_instant(raw: &str) -> bool {
    raw.len() == 20
        && raw.bytes().enumerate().all(|(i, b)| match i {
            4 | 7 => b == b'-',
            10 => b == b'T',
            13 | 16 => b == b':',
            19 => b == b'Z',
            _ => b.is_ascii_digit(),
        })
}

impl LinesRequest {
    fn is_valid(&self) -> bool {
        self.names.len() <= MAX_NAMES
            && self.names.iter().all(|name| is_name(name))
            && is_instant(&self.from)
            && is_instant(&self.to)
            && self.from < self.to
            && matches!(self.what.as_str(), "" | "errors" | "events" | "volume" | "sources")
    }

    fn query(&self) -> String {
        match self.what.as_str() {
            "events" => self.events(),
            "volume" => self.volume(),
            "sources" => self.sources(),
            _ => self.errors(),
        }
    }

    fn period(&self) -> String {
        format!("TimeGenerated >= datetime({}) and TimeGenerated < datetime({})", self.from, self.to)
    }

    fn named(&self) -> String {
        if self.names.is_empty() {
            return String::new();
        }
        let any = self.names.iter().map(|name| format!("source contains '{name}'")).collect::<Vec<_>>().join(" or ");
        format!("| where {any} ")
    }

    /// Everything that the platform of the container apps and of Kubernetes reports, also what is normal.
    fn events(&self) -> String {
        format!(
            "let period = (T:(TimeGenerated:datetime)) {{ T | where {period} }}; \
             union isfuzzy=true \
             (period(Usage) | where false | project TimeGenerated, table='', source='', reason='', line=''), \
             (period(ContainerAppSystemLogs_CL) | project TimeGenerated, table='ContainerAppSystemLogs_CL', source=strcat(ContainerAppName_s, '/', RevisionName_s), reason=strcat(Type_s, ' ', Reason_s), line=Log_s), \
             (period(KubeEvents) | project TimeGenerated, table='KubeEvents', source=strcat(Namespace, '/', Name), reason=strcat(KubeEventType, ' ', Reason), line=Message) \
             {named}| summarize hits=count(), since=min(TimeGenerated), arg_max(TimeGenerated, line) by table, source, reason \
             | project table, source, hits, since, until=TimeGenerated, line=strcat(reason, ': ', substring(line, 0, 1000)) \
             | top {MAX_GROUPS_READ} by hits desc",
            period = self.period(),
            named = self.named(),
        )
    }

    /// Megabytes that each table took in. `Usage` holds no content of a log.
    fn volume(&self) -> String {
        format!(
            "Usage | where {} | summarize mb=round(sum(Quantity)), since=min(TimeGenerated), until=max(TimeGenerated) by DataType, IsBillable, TenantId \
             | project table=DataType, source='', hits=tolong(mb), since, until, line=iff(tobool(IsBillable), 'billed', 'free'), TenantId \
             | top {MAX_GROUPS_READ} by hits desc",
            self.period()
        )
    }

    /// Kilobytes that each repeated message of each application takes in the tables of its lines.
    fn sources(&self) -> String {
        format!(
            "let period = (T:(TimeGenerated:datetime)) {{ T | where {period} }}; \
             union isfuzzy=true \
             (period(Usage) | where false | project TimeGenerated, table='', source='', line='', size=real(0), TenantId), \
             (period(ContainerAppConsoleLogs_CL) | project TimeGenerated, table='ContainerAppConsoleLogs_CL', source=ContainerAppName_s, line=Log_s, size=toreal(_BilledSize), TenantId), \
             (period(ContainerAppSystemLogs_CL) | project TimeGenerated, table='ContainerAppSystemLogs_CL', source=ContainerAppName_s, line=strcat(Reason_s, ': ', Log_s), size=toreal(_BilledSize), TenantId), \
             (period(ContainerLogV2) | project TimeGenerated, table='ContainerLogV2', source=strcat(PodNamespace, '/', PodName), line=tostring(LogMessage), size=toreal(_BilledSize), TenantId), \
             (period(Syslog) | project TimeGenerated, table='Syslog', source=Computer, line=strcat(ProcessName, ': ', SyslogMessage), size=toreal(_BilledSize), TenantId) \
             {named}| extend shape=replace_regex(substring(line, 0, 80), @'[0-9a-fA-F-]{{8,}}|\\d+', '#') \
             | summarize size=sum(size), lines=count(), since=min(TimeGenerated), arg_max(TimeGenerated, line) by table, source, shape, TenantId \
             | project table, source, hits=tolong(size / 1000), since, until=TimeGenerated, line=strcat(lines, ' lines such as ', substring(line, 0, 300)), TenantId \
             | top {MAX_GROUPS_READ} by hits desc",
            period = self.period(),
            named = self.named(),
        )
    }

    /// Every table is optional in a workspace. `Usage` exists in all of them, so the union always has
    /// one table. `"error": null` and the like report that nothing is wrong, so they do not count.
    fn errors(&self) -> String {
        let named = self.named();
        format!(
            "let words = dynamic(['error','exception','panic','panicked','fatal','failed','failure','traceback','critical']); \
             let period = (T:(TimeGenerated:datetime)) {{ T | where TimeGenerated >= datetime({from}) and TimeGenerated < datetime({to}) }}; \
             let written = union isfuzzy=true \
             (period(Usage) | where false | project TimeGenerated, table='', source='', line=''), \
             (period(ContainerAppConsoleLogs_CL) | project TimeGenerated, table='ContainerAppConsoleLogs_CL', source=ContainerAppName_s, line=Log_s), \
             (period(ContainerAppConsoleLogs) | project TimeGenerated, table='ContainerAppConsoleLogs', source=ContainerAppName, line=Log), \
             (period(ContainerLogV2) | project TimeGenerated, table='ContainerLogV2', source=strcat(PodNamespace, '/', PodName), line=tostring(LogMessage)), \
             (period(AppServiceConsoleLogs) | project TimeGenerated, table='AppServiceConsoleLogs', source=tostring(split(_ResourceId, '/')[-1]), line=ResultDescription) \
             | where line has_any (words) \
             | where replace_regex(line, @'(?i)\"?(errors?|failed|failures?|exceptions?)\"?\\s*[:=]\\s*(\"?none\"?|null|0\\b|false|\"\"|\\[\\])', '') has_any (words); \
             let marked = union isfuzzy=true \
             (period(Usage) | where false | project TimeGenerated, table='', source='', line=''), \
             (period(ContainerAppSystemLogs_CL) | where Type_s =~ 'Warning' or Type_s =~ 'Error' | project TimeGenerated, table='ContainerAppSystemLogs_CL', source=ContainerAppName_s, line=strcat(Reason_s, ': ', Log_s)), \
             (period(KubeEvents) | where KubeEventType =~ 'Warning' | project TimeGenerated, table='KubeEvents', source=strcat(Namespace, '/', Name), line=strcat(Reason, ': ', Message)), \
             (period(KubePodInventory) | where ContainerRestartCount > 0 | summarize arg_max(TimeGenerated, ContainerRestartCount, ContainerStatusReason) by Namespace, Name, ContainerName \
              | project TimeGenerated, table='KubePodInventory', source=strcat(Namespace, '/', Name), line=strcat('container restarted ', ContainerRestartCount, ' times since it was created ', ContainerStatusReason)), \
             (period(AppExceptions) | project TimeGenerated, table='AppExceptions', source=AppRoleName, line=strcat(ExceptionType, ': ', OuterMessage)), \
             (period(AppTraces) | where SeverityLevel >= 3 | project TimeGenerated, table='AppTraces', source=AppRoleName, line=Message), \
             (period(FunctionAppLogs) | where Level in~ ('Error', 'Critical') | project TimeGenerated, table='FunctionAppLogs', source=tostring(split(_ResourceId, '/')[-1]), line=Message), \
             (period(Syslog) | where SeverityLevel in~ ('err', 'error', 'crit', 'alert', 'emerg') | project TimeGenerated, table='Syslog', source=Computer, line=strcat(ProcessName, ': ', SyslogMessage)), \
             (period(Event) | where EventLevelName in~ ('Error', 'Critical') | project TimeGenerated, table='Event', source=Computer, line=strcat(Source, ': ', RenderedDescription)); \
             union written, marked {named}\
             | extend line=substring(line, 0, 1000) \
             | extend shape=replace_regex(substring(line, 0, 300), @'[0-9a-fA-F-]{{8,}}|\\d+', '#') \
             | summarize hits=count(), since=min(TimeGenerated), arg_max(TimeGenerated, line) by table, source, shape \
             | project table, source, hits, since, until=TimeGenerated, line \
             | top {MAX_GROUPS_READ} by hits desc",
            from = self.from,
            to = self.to,
        )
    }
}

#[derive(Debug, Default, Serialize, PartialEq, Eq)]
#[serde(crate = "fdai_http_runtime::serde")]
struct LineGroup {
    /// Told only for the volume, where the workspace is the answer.
    #[serde(skip_serializing_if = "String::is_empty")]
    workspace: String,
    table: String,
    source: String,
    count: u64,
    first: String,
    last: String,
    example: String,
}

/// To the second. Log Analytics adds fractions of seven digits.
fn instant(raw: &str) -> String {
    raw.get(..19).map_or_else(String::new, |start| format!("{start}Z"))
}

fn groups_of(answer: &Value) -> Vec<LineGroup> {
    answer["tables"][0]["rows"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|row| {
            let text = |i: usize| row[i].as_str().unwrap_or("").to_string();
            let line = text(5).split_whitespace().collect::<Vec<_>>().join(" ");
            let safe = fdai_domain_core::telemetry_governance::redact_untrusted_log_payload(&line).sanitized;
            LineGroup {
                workspace: text(6),
                table: text(0),
                source: text(1).trim_matches('/').to_string(),
                count: row[2].as_u64().unwrap_or(0),
                first: instant(&text(3)),
                last: instant(&text(4)),
                example: safe.chars().take(MAX_EXAMPLE_CHARS).collect(),
            }
        })
        .collect()
}

/// One query over all these workspaces. `None` when they did not give their whole answer.
async fn read_workspaces(workspaces: &[String], token: &str, asked: &LinesRequest) -> Option<Vec<LineGroup>> {
    let (first, more) = workspaces.split_first()?;
    let body = json!({ "query": asked.query(), "timespan": format!("{}/{}", asked.from, asked.to), "workspaces": more }).to_string();
    let url = format!("{LOG_ANALYTICS_BASE_URL}/v1/workspaces/{first}/query");
    let _turn = QUERIES.acquire().await.ok()?;
    let asking = http_json_request(Method::POST, &url, token, Some(body));
    // A refusal for several does not say which one is meant. Each is asked alone after that.
    let answer = if more.is_empty() { asking.await } else { crate::denied_reads::collect(None, asking).await.0 }.ok()?;
    is_whole(&answer).then(|| groups_of(&answer))
}

/// The health also calls it cut off when a table is missing, so that is looked at first.
fn is_whole(answer: &Value) -> bool {
    let health = fdai_domain_core::telemetry_governance::parse_log_analytics_response_health(answer);
    only_tables_are_missing(answer) || !(health.has_partial_error || health.truncated)
}

/// A workspace without one of the tables says so as an error, and still gives its whole answer.
fn only_tables_are_missing(answer: &Value) -> bool {
    answer["error"]["details"].as_array().is_some_and(|details| {
        !details.is_empty()
            && details.iter().all(|detail| {
                let message = detail["innererror"]["message"].as_str().unwrap_or("");
                message.contains("Failed to resolve table")
            })
    })
}

/// The groups of each query with the number of its workspaces.
fn summary(read: Vec<(usize, Option<Vec<LineGroup>>)>, skipped: usize) -> Value {
    let count = |answered: bool| read.iter().filter(|(_, groups)| groups.is_some() == answered).map(|(n, _)| n).sum::<usize>();
    let (answered, unread) = (count(true), count(false) + skipped);
    let mut groups: Vec<LineGroup> = read.into_iter().filter_map(|(_, groups)| groups).flatten().collect();
    let total: u64 = groups.iter().map(|group| group.count).sum();
    groups.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| b.last.cmp(&a.last)));
    groups.truncate(MAX_GROUPS);
    json!({ "workspaces_read": answered, "workspaces_unread": unread, "total": total, "groups": groups, "execution_authority": false })
}

pub(super) async fn handle_log_lines(
    State(state): State<AzureLogObserverState>,
    headers: HeaderMap,
    Json(asked): Json<LinesRequest>,
) -> Response {
    if let Err(resp) = crate::effect_observation_gateway::require_internal_reader(&headers).await {
        return resp;
    }
    match read_lines(&state, &asked, DEADLINE).await {
        Ok(lines) => fdai_http_runtime::json_no_store(StatusCode::OK, lines),
        Err((status, code)) => {
            fdai_http_runtime::json_no_store(status, json!({ "error": code, "execution_authority": false }))
        }
    }
}

/// The same reading for another part of Core. `what` and `names` are checked like those of the route.
///
/// # Errors
/// The code says why nothing could be read.
pub(crate) async fn read_for_question(what: &str, names: Vec<String>, from: String, to: String) -> Result<Value, &'static str> {
    static STATE: std::sync::OnceLock<AzureLogObserverState> = std::sync::OnceLock::new();
    let asked = LinesRequest { names, from, to, what: what.to_string() };
    read_lines(STATE.get_or_init(AzureLogObserverState::from_env), &asked, DEADLINE_OF_A_LOOK).await.map_err(|(_, code)| code)
}

/// A query that was checked before (`checked_read`), in one workspace or one Application Insights resource.
/// `resource` is its full id.
///
/// # Errors
/// Says in the words of Azure what was wrong.
pub(crate) async fn query_one(resource: &str, query: &str, from: &str, to: &str) -> Result<Value, String> {
    let body = json!({ "query": query, "timespan": format!("{from}/{to}") }).to_string();
    if let Some(person) = crate::denied_reads::person() {
        // The sign-in of a person is for Azure Resource Manager, which answers the same query.
        let version = if resource.to_ascii_lowercase().contains("/microsoft.insights/components/") { "2018-04-20" } else { "2017-10-01" };
        let url = format!("{}{resource}/query?api-version={version}", super::ARM_BASE_URL);
        return http_json_request(Method::POST, &url, &person, Some(body)).await;
    }
    static STATE: std::sync::OnceLock<AzureLogObserverState> = std::sync::OnceLock::new();
    let state = STATE.get_or_init(AzureLogObserverState::from_env);
    let token = AzureLogObserverState::acquire_cached_token(&state.log_token_cache, LOG_ANALYTICS_SCOPE, false);
    let token = token.await.map_err(|_| String::from("Azure gave no access to the logs"))?;
    let _turn = QUERIES.acquire().await.map_err(|_| String::from("the logs are closed"))?;
    http_json_request(Method::POST, &format!("{LOG_ANALYTICS_BASE_URL}/v1{resource}/query"), &token, Some(body)).await
}

async fn read_lines(state: &AzureLogObserverState, asked: &LinesRequest, deadline: Duration) -> Result<Value, (StatusCode, &'static str)> {
    if !asked.is_valid() {
        return Err((StatusCode::BAD_REQUEST, "invalid_log_line_request"));
    }
    let Some(cfg) = state.config.database_url.as_deref().and_then(|dsn| PgConnectionConfig::from_dsn(dsn).ok()) else {
        return Err((StatusCode::SERVICE_UNAVAILABLE, "store_unavailable"));
    };
    let until = tokio::time::Instant::now() + deadline;
    let found = tokio::time::timeout_at(until, discover_approved_log_workspaces_with_pg(&cfg, state.config.workspace_id.as_deref())).await;
    let Ok(found) = found else {
        return Err((StatusCode::GATEWAY_TIMEOUT, "log_workspaces_timeout"));
    };
    if found.queryable.is_empty() {
        return Ok(summary(Vec::new(), found.skipped_private_only_count));
    }
    let token = AzureLogObserverState::acquire_cached_token(&state.log_token_cache, LOG_ANALYTICS_SCOPE, false);
    let Ok(Ok(token)) = tokio::time::timeout_at(until, token).await else {
        return Err((StatusCode::BAD_GATEWAY, "log_access_unavailable"));
    };
    let now = crate::azure_log_observer_telemetry::current_unix_secs_now();
    let (resting, open): (Vec<String>, Vec<String>) = found
        .queryable
        .into_iter()
        .partition(|w| crate::azure_log_observer_telemetry::is_workspace_circuit_open(w, now).is_some());
    let mut read = vec![(resting.len(), None)];
    let ask = |some| tokio::time::timeout_at(until, read_workspaces(some, &token, asked));
    let parts = futures_util::future::join_all(open.chunks(WORKSPACES_OF_A_QUERY).map(|some| async move {
        match ask(some).await {
            // One workspace that refuses spoils the query for the others, so each is asked alone.
            Ok(None) if some.len() > 1 => {
                let alone = futures_util::future::join_all(some.chunks(1).map(ask)).await;
                alone.into_iter().map(|groups| (1, groups.ok().flatten())).collect()
            }
            whole => vec![(some.len(), whole.ok().flatten())],
        }
    }));
    read.extend(parts.await.into_iter().flatten());
    Ok(summary(read, found.skipped_private_only_count))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asked(names: &[&str], from: &str, to: &str) -> LinesRequest {
        LinesRequest { names: names.iter().map(|n| (*n).to_string()).collect(), from: from.into(), to: to.into(), what: String::new() }
    }

    #[test]
    fn only_plain_names_and_instants_reach_the_query() {
        let (from, to) = ("2026-12-28T01:00:00Z", "2026-12-28T02:00:00Z");
        let good = asked(&["app-one"], from, to);
        assert!(good.is_valid());
        assert!(good.query().contains("| where source contains 'app-one' |"));
        assert!(!asked(&[], from, to).query().contains("source contains"));
        assert!(!asked(&["x' or 1==1 //"], from, to).is_valid());
        assert!(!asked(&[], "ago(7d)) | search *  ", to).is_valid());
        assert!(!asked(&[], to, from).is_valid());
    }

    #[test]
    fn each_question_has_its_own_fixed_query() {
        let ask = |what: &str| LinesRequest { what: what.into(), ..asked(&["app-one"], "2026-12-28T01:00:00Z", "2026-12-28T02:00:00Z") };
        assert_eq!(ask("").query(), ask("errors").query());
        assert!(ask("events").query().contains("source contains 'app-one'") && ask("volume").query().starts_with("Usage"));
        assert!(["volume", "sources"].iter().all(|what| ask(what).query().contains(", TenantId | top 1000 by hits")), "{}", ask("volume").query());
        assert!(ask("volume").is_valid() && !ask("search *").is_valid());
    }

    #[test]
    fn an_answer_counts_what_was_not_read_and_hides_secrets() {
        let answer = json!({"tables": [{"rows": [
            ["ContainerLogV2", "shop/pod-a", 3, "2026-12-28T01:00:00.1234567Z", "2026-12-28T01:30:00.1Z", "error: login password=hunter2\n refused"],
            ["KubeEvents", "shop/pod-b", 5, "2026-12-28T01:00:00Z", "2026-12-28T01:10:00Z", "BackOff: restarting"]
        ]}]});
        let value = summary(vec![(24, Some(groups_of(&answer))), (1, None)], 1);
        assert_eq!((&value["workspaces_read"], &value["workspaces_unread"], &value["total"]), (&json!(24), &json!(2), &json!(8)));
        assert_eq!(value["groups"][0]["source"], "shop/pod-b");
        assert_eq!(value["groups"][1]["first"], "2026-12-28T01:00:00Z");
        let example = value["groups"][1]["example"].as_str().expect("text");
        assert!(example.contains("refused") && !example.contains("hunter2"), "{example}");
    }

    #[test]
    fn a_missing_table_is_a_whole_answer_and_another_error_is_not() {
        let answer = |message: &str| json!({"error": {"code": "PartialError", "details": [{"innererror": {"message": message}}]}});
        assert!(is_whole(&answer("'where' operator: Failed to resolve table or scalar expression named 'KubeEvents'")));
        assert!(!is_whole(&answer("Query result set has exceeded the limits")));
        assert!(!is_whole(&json!({"error": {"code": "PartialError"}})));
    }

    /// Reads the real workspaces of the installation that `FDAI_DATABASE_URL` belongs to, and changes nothing.
    #[tokio::test]
    #[ignore = "needs Azure: set FDAI_DATABASE_URL, FDAI_LOG_LINES_FROM, FDAI_LOG_LINES_TO and FDAI_LOG_LINES_FILE"]
    async fn real_workspaces_answer_in_time() {
        if std::env::var("FDAI_LOG_LINES_FROM").is_err() {
            println!("skipped: FDAI_LOG_LINES_FROM is not set");
            return;
        }
        let var = |name: &str| std::env::var(name).unwrap_or_else(|_| panic!("{name} is not set"));
        let mut request = asked(&[], &var("FDAI_LOG_LINES_FROM"), &var("FDAI_LOG_LINES_TO"));
        request.what = std::env::var("FDAI_LOG_LINES_WHAT").unwrap_or_default();
        for deadline in [DEADLINE_OF_A_LOOK, DEADLINE] {
            let started = Instant::now();
            let lines = read_lines(&AzureLogObserverState::from_env(), &request, deadline).await.expect("lines");
            println!("{:?} {} read {} unread", started.elapsed(), lines["workspaces_read"], lines["workspaces_unread"]);
        }
        let lines = read_lines(&AzureLogObserverState::from_env(), &request, DEADLINE).await.expect("lines");
        assert!(lines["workspaces_read"].as_u64() > Some(0));
        std::fs::write(var("FDAI_LOG_LINES_FILE"), lines.to_string()).expect("written");
    }

    #[tokio::test]
    async fn nobody_reads_lines_without_signing_in() {
        let request = asked(&[], "2026-12-28T01:00:00Z", "2026-12-28T02:00:00Z");
        let response = handle_log_lines(State(AzureLogObserverState::from_env()), HeaderMap::new(), Json(request)).await;
        assert!(!response.status().is_success(), "{}", response.status());
    }
}
