//! The error lines of applications, for one question of an operator. The query is fixed. Only names and
//! the period come from the request, and both are checked before they reach it.

use super::*;
use fdai_http_runtime::axum::{http::HeaderMap, response::Response, Json};
use fdai_http_runtime::serde::Deserialize;

const MAX_NAMES: usize = 10;
const MAX_GROUPS_OF_A_WORKSPACE: usize = 200;
const MAX_GROUPS: usize = 30;
const MAX_EXAMPLE_CHARS: usize = 300;
/// The Console waits six seconds.
const DEADLINE: Duration = Duration::from_millis(5_200);

#[derive(Debug, Deserialize)]
#[serde(crate = "fdai_http_runtime::serde", deny_unknown_fields)]
pub(super) struct LinesRequest {
    #[serde(default)]
    names: Vec<String>,
    from: String,
    to: String,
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
    }

    /// Every table is optional in a workspace. `Usage` exists in all of them, so the union always has
    /// one table. `"error": null` and the like report that nothing is wrong, so they do not count.
    fn query(&self) -> String {
        let named = if self.names.is_empty() {
            String::new()
        } else {
            let any = self.names.iter().map(|name| format!("source contains '{name}'")).collect::<Vec<_>>().join(" or ");
            format!("| where {any} ")
        };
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
             | top {MAX_GROUPS_OF_A_WORKSPACE} by hits desc",
            from = self.from,
            to = self.to,
        )
    }
}

#[derive(Debug, Default, Serialize, PartialEq, Eq)]
#[serde(crate = "fdai_http_runtime::serde")]
struct LineGroup {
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

/// `None` when the workspace did not give its whole answer in time.
async fn read_workspace(workspace: String, token: String, body: String) -> Option<Vec<LineGroup>> {
    let now = crate::azure_log_observer_telemetry::current_unix_secs_now();
    if crate::azure_log_observer_telemetry::is_workspace_circuit_open(&workspace, now).is_some() {
        return None;
    }
    let url = format!("{LOG_ANALYTICS_BASE_URL}/v1/workspaces/{workspace}/query");
    let answer = http_json_request(Method::POST, &url, &token, Some(body)).await.ok()?;
    let health = fdai_domain_core::telemetry_governance::parse_log_analytics_response_health(&answer);
    let whole = !health.has_partial_error || only_tables_are_missing(&answer);
    (whole && !health.truncated).then(|| groups_of(&answer))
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

fn summary(read: Vec<Option<Vec<LineGroup>>>, skipped: usize) -> Value {
    let answered = read.iter().flatten().count();
    let unread = read.len() - answered + skipped;
    let mut groups: Vec<LineGroup> = read.into_iter().flatten().flatten().collect();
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
    match read_lines(&state, &asked).await {
        Ok(lines) => fdai_http_runtime::json_no_store(StatusCode::OK, lines),
        Err((status, code)) => {
            fdai_http_runtime::json_no_store(status, json!({ "error": code, "execution_authority": false }))
        }
    }
}

async fn read_lines(state: &AzureLogObserverState, asked: &LinesRequest) -> Result<Value, (StatusCode, &'static str)> {
    if !asked.is_valid() {
        return Err((StatusCode::BAD_REQUEST, "invalid_log_line_request"));
    }
    let Some(cfg) = state.config.database_url.as_deref().and_then(|dsn| PgConnectionConfig::from_dsn(dsn).ok()) else {
        return Err((StatusCode::SERVICE_UNAVAILABLE, "store_unavailable"));
    };
    let until = tokio::time::Instant::now() + DEADLINE;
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
    let body = json!({ "query": asked.query(), "timespan": format!("{}/{}", asked.from, asked.to) }).to_string();
    let slots = Arc::new(tokio::sync::Semaphore::new(16));
    let reads = found.queryable.into_iter().map(|workspace| {
        let (slots, token, body) = (Arc::clone(&slots), token.clone(), body.clone());
        async move {
            tokio::time::timeout_at(until, async {
                let _slot = slots.acquire_owned().await.ok()?;
                read_workspace(workspace, token, body).await
            })
            .await
            .ok()
            .flatten()
        }
    });
    let read = futures_util::future::join_all(reads).await;
    Ok(summary(read, found.skipped_private_only_count))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asked(names: &[&str], from: &str, to: &str) -> LinesRequest {
        LinesRequest { names: names.iter().map(|n| (*n).to_string()).collect(), from: from.into(), to: to.into() }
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
    fn an_answer_counts_what_was_not_read_and_hides_secrets() {
        let answer = json!({"tables": [{"rows": [
            ["ContainerLogV2", "shop/pod-a", 3, "2026-12-28T01:00:00.1234567Z", "2026-12-28T01:30:00.1Z", "error: login password=hunter2\n refused"],
            ["KubeEvents", "shop/pod-b", 5, "2026-12-28T01:00:00Z", "2026-12-28T01:10:00Z", "BackOff: restarting"]
        ]}]});
        let value = summary(vec![Some(groups_of(&answer)), None], 1);
        assert_eq!((&value["workspaces_read"], &value["workspaces_unread"], &value["total"]), (&json!(1), &json!(2), &json!(8)));
        assert_eq!(value["groups"][0]["source"], "shop/pod-b");
        assert_eq!(value["groups"][1]["first"], "2026-12-28T01:00:00Z");
        let example = value["groups"][1]["example"].as_str().expect("text");
        assert!(example.contains("refused") && !example.contains("hunter2"), "{example}");
    }

    #[test]
    fn a_missing_table_is_a_whole_answer_and_another_error_is_not() {
        let answer = |message: &str| json!({"error": {"code": "PartialError", "details": [{"innererror": {"message": message}}]}});
        assert!(only_tables_are_missing(&answer("'where' operator: Failed to resolve table or scalar expression named 'KubeEvents'")));
        assert!(!only_tables_are_missing(&answer("Query result set has exceeded the limits")));
        assert!(!only_tables_are_missing(&json!({"error": {"code": "PartialError"}})));
    }

    /// Reads the real workspaces of the installation that `FDAI_DATABASE_URL` belongs to, and changes nothing.
    #[tokio::test]
    #[ignore = "needs Azure: set FDAI_DATABASE_URL, FDAI_LOG_LINES_FROM, FDAI_LOG_LINES_TO and FDAI_LOG_LINES_FILE"]
    async fn real_workspaces_answer_in_time() {
        let var = |name: &str| std::env::var(name).unwrap_or_else(|_| panic!("{name} is not set"));
        let request = asked(&[], &var("FDAI_LOG_LINES_FROM"), &var("FDAI_LOG_LINES_TO"));
        let started = Instant::now();
        let lines = read_lines(&AzureLogObserverState::from_env(), &request).await.expect("lines");
        assert!(started.elapsed() < Duration::from_secs(6), "{:?}", started.elapsed());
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
