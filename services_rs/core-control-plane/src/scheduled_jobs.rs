// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The short commands that a scheduled job starts from the Core image.
//!
//! A job must never start a second Core. That Core would take events away from the agents and has
//! neither the rights nor the network access to handle them.

use fdai_http_runtime::http_body_util::{BodyExt, Full, Limited};
use fdai_http_runtime::hyper::{self, body::Bytes};
use fdai_http_runtime::pg_adapter::{PgConnectionConfig, PgWireClient};
use fdai_http_runtime::serde_json::{self, Value};
use std::time::Duration;

const WAIT: Duration = Duration::from_secs(20);

/// The command in the arguments. The values of the server's own options are no command.
#[must_use]
pub fn command(args: &[String]) -> Option<&str> {
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--host" | "--port" | "--static-dir" => drop(args.next()),
            option if option.starts_with('-') => {}
            command => return Some(command),
        }
    }
    None
}

/// Runs one job and returns what it found.
///
/// # Errors
/// Returns what is wrong when the check fails or the command is not known.
pub async fn run(command: &str) -> Result<String, String> {
    match command {
        "canary" => canary().await,
        "cost-collector" => cost_age().await,
        _ => Err(format!("unknown command: {command}")),
    }
}

fn setting(names: &[&str]) -> Result<String, String> {
    names
        .iter()
        .find_map(|name| std::env::var(name).ok().filter(|value| !value.trim().is_empty()))
        .map(|value| value.trim().to_string())
        .ok_or_else(|| format!("{} is not set", names[0]))
}

/// Asks the running Core for its agents, which needs the network, the token, and the database.
async fn canary() -> Result<String, String> {
    let core = setting(&["FDAI_CORE_URL"])?;
    let request = hyper::Request::get(format!("{}/internal/pantheon/roster", core.trim_end_matches('/')))
        .header("x-fdai-operator-token", setting(&["FDAI_OPERATOR_CONTROL_TOKEN"])?)
        .body(Full::new(Bytes::new()))
        .map_err(|_| String::from("FDAI_CORE_URL is not valid"))?;
    let client = fdai_http_runtime::build_service_http_client::<Full<Bytes>>(WAIT, 1, WAIT);
    let exchange = async {
        let answer = client.request(request).await.map_err(|_| "Core is not reachable")?;
        let status = answer.status().as_u16();
        let body = Limited::new(answer.into_body(), 1024 * 1024).collect().await;
        let body = body.map_err(|_| "Core did not finish its answer")?.to_bytes();
        Ok::<_, &str>((status, serde_json::from_slice(&body).unwrap_or(Value::Null)))
    };
    let (status, roster) =
        tokio::time::timeout(WAIT, exchange).await.unwrap_or(Err("Core did not answer in time"))?;
    judge(status, &roster)
}

fn judge(status: u16, roster: &Value) -> Result<String, String> {
    if status != 200 {
        return Err(format!("Core answered with status {status}"));
    }
    let agents = roster["agents"].as_array().filter(|agents| !agents.is_empty());
    let agents = agents.ok_or("Core did not list its agents")?;
    let unhealthy: Vec<String> = agents
        .iter()
        .filter(|agent| agent["state"] != "active")
        .map(|agent| {
            let text = |name: &str| agent[name].as_str().unwrap_or("unknown").to_string();
            format!("{} is {}", text("agent"), text("state"))
        })
        .collect();
    if unhealthy.is_empty() {
        Ok(format!("Core answers and all {} agents are active", agents.len()))
    } else {
        Err(unhealthy.join(", "))
    }
}

/// Core itself collects the costs. This reports how recent they are.
async fn cost_age() -> Result<String, String> {
    let dsn = setting(&["FDAI_DATABASE_URL", "FDAI_STATE_STORE_DSN"])?;
    let sql = "SELECT COALESCE(max(observed_at)::text, 'never') FROM cost_observation";
    let rows = PgWireClient::query_once(&PgConnectionConfig::from_dsn(&dsn)?, sql).await?.rows;
    let newest = rows.first().and_then(|row| row.first().cloned().flatten()).unwrap_or_default();
    Ok(format!("Core collected the newest cost: {newest}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use fdai_http_runtime::serde_json::json;

    fn found(args: &[&str]) -> Option<String> {
        let args: Vec<String> = args.iter().map(ToString::to_string).collect();
        command(&args).map(str::to_string)
    }

    #[test]
    fn a_job_is_told_apart_from_the_options_of_the_server() {
        let server = ["--host", "0.0.0.0", "--port", "8014"];
        assert_eq!(found(&server), None);
        assert_eq!(found(&[&server[..], &["canary"]].concat()).as_deref(), Some("canary"));
        assert_eq!(found(&["--check"]), None);
    }

    #[tokio::test]
    async fn an_unknown_command_is_refused() {
        assert!(run("serve").await.is_err());
    }

    #[test]
    fn the_canary_names_every_agent_that_does_not_work() {
        let roster = |state: &str| {
            json!({"agents": [{"agent": "Odin", "state": "active"}, {"agent": "Thor", "state": state}]})
        };
        assert!(judge(200, &roster("active")).is_ok());
        assert_eq!(judge(200, &roster("degraded")), Err(String::from("Thor is degraded")));
        assert!(judge(200, &json!({})).is_err());
        assert!(judge(401, &roster("active")).is_err());
    }
}
