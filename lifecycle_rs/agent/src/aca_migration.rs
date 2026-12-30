// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Runs the database migration of a release as a Container Apps job, before an app gets a new image.
//!
//! The job uses the migrator image of the release. That image records each migration file in the database and
//! applies it at most once, so a repeated run is safe. The job reads the database address in the same way as
//! the Core app: with the same secret (mostly a Key Vault reference), identity and CA certificate.

use super::*;
use std::collections::BTreeSet;

/// The updater script uses the same name, so the two never run a migration at the same time.
const MIGRATION_JOB: &str = "caj-fdai-update-migrate";
const DATABASE_URL_ENV: &str = "FDAI_DATABASE_URL";
const DATABASE_CA_VOLUME: &str = "fdai-postgres-ca";
const JOB_READY_TIMEOUT: Duration = Duration::from_secs(300);
pub(crate) const MIGRATION_TIMEOUT: Duration = Duration::from_secs(1800);

/// How the error ends when Azure accepted the job and could not create it.
const FAILED_STATE: &str = "is in state Failed";

fn items<'a>(doc: &'a Value, pointer: &str) -> &'a [Value] {
    doc.pointer(pointer).and_then(Value::as_array).map_or(&[], Vec::as_slice)
}

fn text<'a>(doc: &'a Value, key: &str) -> &'a str {
    doc.get(key).and_then(Value::as_str).unwrap_or_default()
}

fn arm_error(doc: &Value) -> &str {
    doc.pointer("/error/message").and_then(Value::as_str).unwrap_or("no reason given")
}

/// The job that migrates the database of the Core app `core`. `secrets` are the secrets of that app.
fn migration_job(core: &Value, container: &str, secrets: &[Value], image: &str) -> Result<Value, String> {
    let container = items(core, "/properties/template/containers")
        .iter()
        .find(|c| text(c, "name") == container)
        .ok_or_else(|| format!("the Core app has no container '{container}'"))?;
    let database_url = items(container, "/env")
        .iter()
        .find(|env| text(env, "name") == DATABASE_URL_ENV && !text(env, "secretRef").is_empty())
        .ok_or_else(|| format!("the Core app has no secret for {DATABASE_URL_ENV}"))?;
    let mut needed = BTreeSet::from([text(database_url, "secretRef")]);

    // The address of a database that runs next to the apps names a CA file, so the job needs that file too.
    let named = |value: &&Value, key: &str| text(value, key) == DATABASE_CA_VOLUME;
    let mounts: Vec<&Value> = items(container, "/volumeMounts").iter().filter(|m| named(m, "volumeName")).collect();
    let volumes: Vec<&Value> =
        items(core, "/properties/template/volumes").iter().filter(|v| named(v, "name")).collect();
    needed.extend(volumes.iter().flat_map(|v| items(v, "/secrets")).map(|s| text(s, "secretRef")));

    let host = extract_registry_host(image).unwrap_or_default();
    let registries: Vec<&Value> = items(core, "/properties/configuration/registries")
        .iter()
        .filter(|r| text(r, "server").eq_ignore_ascii_case(&host))
        .collect();
    needed.extend(registries.iter().map(|r| text(r, "passwordSecretRef")));

    let mut job_secrets = Vec::new();
    for name in needed.into_iter().filter(|name| !name.is_empty()) {
        let secret = secrets
            .iter()
            .find(|secret| text(secret, "name") == name)
            .ok_or_else(|| format!("the Core app has no secret '{name}'"))?;
        job_secrets.push(if text(secret, "keyVaultUrl").is_empty() {
            json!({ "name": name, "value": text(secret, "value") })
        } else {
            json!({ "name": name, "keyVaultUrl": secret["keyVaultUrl"], "identity": secret["identity"] })
        });
    }

    let identities: serde_json::Map<String, Value> = core
        .pointer("/identity/userAssignedIdentities")
        .and_then(Value::as_object)
        .map(|ids| ids.keys().map(|id| (id.clone(), json!({}))).collect())
        .unwrap_or_default();
    let identity = if identities.is_empty() {
        json!({ "type": "None" })
    } else {
        json!({ "type": "UserAssigned", "userAssignedIdentities": identities })
    };
    Ok(json!({
        "location": core["location"],
        "identity": identity,
        "properties": {
            "environmentId": core.pointer("/properties/environmentId")
                .or_else(|| core.pointer("/properties/managedEnvironmentId")),
            "configuration": {
                "triggerType": "Manual",
                "replicaTimeout": MIGRATION_TIMEOUT.as_secs(),
                "replicaRetryLimit": 0,
                "registries": registries,
                "secrets": job_secrets,
                "manualTriggerConfig": { "replicaCompletionCount": 1, "parallelism": 1 },
            },
            "template": {
                "volumes": volumes,
                "containers": [{
                    "name": "pg-migrator",
                    "image": image,
                    "resources": { "cpu": 0.5, "memory": "1Gi" },
                    "env": [database_url],
                    "volumeMounts": mounts,
                }],
            },
        },
    }))
}

impl AcaWorkloadExecutor {
    fn migration_job_url(&self, path: &str) -> String {
        format!(
            "{}/subscriptions/{}/resourceGroups/{}/providers/Microsoft.App/jobs/{MIGRATION_JOB}{path}?api-version={}",
            self.config.arm_base_url.trim().trim_end_matches('/'),
            self.config.subscription_id,
            self.config.resource_group,
            self.config.api_version,
        )
    }

    async fn migration_call(&self, method: &str, path: &str, body: Option<&Value>) -> Result<Value, String> {
        let body = body
            .map(serde_json::to_vec)
            .transpose()
            .map_err(|e| format!("failed to serialize the migration job: {e}"))?;
        let (status, doc) = self.arm_request(method, &self.migration_job_url(path), body).await?;
        if !(200..300).contains(&status) {
            return Err(format!("ARM {method} job {MIGRATION_JOB}{path} failed (HTTP {status}): {}", arm_error(&doc)));
        }
        Ok(doc)
    }

    /// The execution that still runs, and the image that it uses.
    async fn running_migration(&self) -> Result<Option<(String, String)>, String> {
        let (status, job) = self.arm_request("GET", &self.migration_job_url(""), None).await?;
        if status == 404 {
            return Ok(None);
        }
        if status != 200 {
            return Err(format!("ARM GET job {MIGRATION_JOB} failed (HTTP {status}): {}", arm_error(&job)));
        }
        let executions = self.migration_call("GET", "/executions", None).await?;
        let running = items(&executions, "/value").iter().find(|execution| {
            let state = execution.pointer("/properties/status").and_then(Value::as_str).unwrap_or_default();
            matches!(state, "Running" | "Processing" | "Unknown")
        });
        Ok(running.map(|execution| {
            let image = find_container_image(&job, "pg-migrator").unwrap_or_default();
            (text(execution, "name").to_string(), image)
        }))
    }

    async fn create_migration_job(&self, image: &str) -> Result<(), String> {
        let core = self
            .config
            .component_apps
            .get("core-control-plane")
            .ok_or_else(|| String::from("the Core app is not known, and the migration needs its database address"))?;
        let app = self.fetch_app(&core.app_name).await?;
        let secrets = self.list_app_secrets(&core.app_name).await?;
        let job = migration_job(&app, &core.container_name, &secrets, image)?;
        let mut attempt = 1;
        loop {
            match self.send_migration_job(&job).await {
                // The job has not started yet, so sending it again is safe.
                Err(error) if attempt < CHANGE_ATTEMPTS && (is_refused_pull(&error) || error.ends_with(FAILED_STATE)) => {
                    eprintln!("[fdai-agent] {error} (attempt {attempt}/{CHANGE_ATTEMPTS}); sending the job again");
                    attempt += 1;
                    tokio::time::sleep(self.change_retry_delay()).await;
                }
                sent => return sent,
            }
        }
    }

    async fn send_migration_job(&self, job: &Value) -> Result<(), String> {
        self.migration_call("PUT", "", Some(job)).await?;
        let deadline = Instant::now() + JOB_READY_TIMEOUT;
        loop {
            let live = self.migration_call("GET", "", None).await?;
            match live.pointer("/properties/provisioningState").and_then(Value::as_str) {
                Some("Succeeded") => return Ok(()),
                Some(state @ ("Failed" | "Canceled")) => return Err(format!("job {MIGRATION_JOB} is in state {state}")),
                _ if Instant::now() >= deadline => return Err(format!("job {MIGRATION_JOB} did not become ready")),
                _ => tokio::time::sleep(self.poll_interval()).await,
            }
        }
    }

    fn poll_interval(&self) -> Duration {
        Duration::from_millis(self.config.poll_ready_interval_ms.max(10))
    }

    async fn start_migration(&self) -> Result<String, String> {
        let started = self.migration_call("POST", "/start", None).await?;
        let name = text(&started, "name");
        if name.is_empty() {
            return Err(format!("job {MIGRATION_JOB} was started, but Azure named no execution"));
        }
        Ok(name.to_string())
    }

    /// Waits for the end of an execution. A migration that takes too long is left alone, because stopping it
    /// in the middle helps nobody.
    async fn migration_succeeded(&self, execution: &str) -> Result<bool, String> {
        let deadline = Instant::now() + MIGRATION_TIMEOUT + JOB_READY_TIMEOUT;
        loop {
            let state = match self.migration_call("GET", &format!("/executions/{execution}"), None).await {
                Ok(doc) => doc.pointer("/properties/status").and_then(Value::as_str).unwrap_or_default().to_string(),
                Err(error) => error, // A failed read says nothing about the migration.
            };
            match state.as_str() {
                "Succeeded" => return Ok(true),
                "Failed" | "Stopped" | "Degraded" => return Ok(false),
                _ if Instant::now() >= deadline => {
                    return Err(format!("the database migration {execution} did not finish in time (last state: {state})"));
                }
                _ => tokio::time::sleep(self.poll_interval()).await,
            }
        }
    }

    /// Migrates the database with `image`. An agent that restarted during a migration waits for that one.
    pub(super) async fn migrate_database(&self, image: &str) -> Result<(), String> {
        let mut execution = match self.running_migration().await? {
            Some((running, running_image)) if running_image == image => running,
            Some((running, running_image)) => {
                return Err(format!("another database migration still runs ({running}, {running_image})"));
            }
            None => {
                self.create_migration_job(image).await?;
                self.start_migration().await?
            }
        };
        if !self.migration_succeeded(&execution).await? {
            // Azure doesn't repeat a refused image pull for a job, so one more start is worth it.
            eprintln!("[fdai-agent] the database migration {execution} failed; starting it once more");
            execution = self.start_migration().await?;
            if !self.migration_succeeded(&execution).await? {
                return Err(format!(
                    "the database migration failed twice (last execution: {execution}). The job {MIGRATION_JOB} is kept, so its log can be read"
                ));
            }
        }
        if let Err(error) = self.migration_call("DELETE", "", None).await {
            eprintln!("[fdai-agent] the database was migrated, but its job was not deleted: {error}");
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn core(extra_volume: Value, mount: Value) -> Value {
        json!({
            "location": "koreacentral",
            "identity": { "type": "UserAssigned", "userAssignedIdentities": { "/id/core": { "principalId": "x" } } },
            "properties": {
                "environmentId": "/env/1",
                "configuration": { "registries": [
                    { "server": "cr1.azurecr.io", "identity": "/id/core" },
                    { "server": "other.example", "username": "u", "passwordSecretRef": "other-password" },
                ] },
                "template": { "volumes": extra_volume, "containers": [{
                    "name": "ca-core", "image": "cr1.azurecr.io/fdai-core-control-plane@sha256:1",
                    "env": [
                        { "name": "FDAI_DATABASE_URL", "secretRef": "fdai-database-url" },
                        { "name": "OTHER", "secretRef": "other-secret" },
                    ],
                    "volumeMounts": mount,
                }] },
            },
        })
    }

    #[test]
    fn the_job_gets_only_what_the_migration_needs() {
        let secrets = [
            json!({ "name": "fdai-database-url", "keyVaultUrl": "https://kv/secrets/db", "identity": "/id/core", "value": "never-copied" }),
            json!({ "name": "other-secret", "value": "other" }),
            json!({ "name": "fdai-postgres-ca", "value": "PEM" }),
        ];
        let app = core(
            json!([{ "name": "data" }, { "name": "fdai-postgres-ca", "storageType": "Secret",
                "secrets": [{ "secretRef": "fdai-postgres-ca", "path": "ca.crt" }] }]),
            json!([{ "volumeName": "data", "mountPath": "/data" },
                { "volumeName": "fdai-postgres-ca", "mountPath": "/etc/fdai/pg-ca" }]),
        );
        let job = migration_job(&app, "ca-core", &secrets, "cr1.azurecr.io/fdai-pg-migrator@sha256:2").unwrap();
        let settings = &job["properties"]["configuration"];
        assert_eq!(
            settings["secrets"],
            json!([
                { "name": "fdai-database-url", "keyVaultUrl": "https://kv/secrets/db", "identity": "/id/core" },
                { "name": "fdai-postgres-ca", "value": "PEM" },
            ])
        );
        assert_eq!(settings["registries"], json!([{ "server": "cr1.azurecr.io", "identity": "/id/core" }]));
        assert_eq!(job["identity"]["userAssignedIdentities"], json!({ "/id/core": {} }));
        assert_eq!(job["properties"]["environmentId"], "/env/1");
        let template = &job["properties"]["template"];
        assert_eq!(template["volumes"].as_array().map(Vec::len), Some(1));
        let container = &template["containers"][0];
        assert_eq!(container["volumeMounts"], json!([{ "volumeName": "fdai-postgres-ca", "mountPath": "/etc/fdai/pg-ca" }]));
        assert_eq!(container["env"], json!([{ "name": "FDAI_DATABASE_URL", "secretRef": "fdai-database-url" }]));
    }

    #[test]
    fn a_job_without_a_database_address_is_refused() {
        let app = core(json!([]), json!([]));
        let error = migration_job(&app, "ca-core", &[], "cr1.azurecr.io/fdai-pg-migrator@sha256:2").unwrap_err();
        assert!(error.contains("fdai-database-url"), "{error}");
        assert!(migration_job(&app, "another", &[], "cr1.azurecr.io/x@sha256:2").is_err());
    }
}
