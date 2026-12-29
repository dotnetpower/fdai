//! One KQL query of the model, in one workspace or one Application Insights resource.

use super::*;

/// One row more than is shown, so that a cut is seen.
const TAKEN: usize = MAX_ROWS + 1;
const TABLES: &str = "union withsource=InTable * | summarize Rows=count(), Newest=max(TimeGenerated) by InTable | order by Rows desc";
const TABLES_OF_A_COMPONENT: &str = "union withsource=InTable requests, dependencies, exceptions, traces, availabilityResults, customEvents, customMetrics, pageViews, performanceCounters \
    | summarize Rows=count(), Newest=max(timestamp) by InTable | order by Rows desc";

/// The rows with the names of their columns. A line of a log can hold a secret of the application.
fn rows_of(answer: &Value) -> Vec<Value> {
    let table = &answer["tables"][0];
    let names: Vec<&str> = table["columns"].as_array().into_iter().flatten().map(|c| c["name"].as_str().unwrap_or("")).collect();
    let safe = |cell: &Value| match cell {
        Value::String(text) => json!(fdai_domain_core::telemetry_governance::redact_untrusted_log_payload(text).sanitized),
        other => other.clone(),
    };
    let rows = table["rows"].as_array().into_iter().flatten();
    rows.map(|row| Value::Object(names.iter().zip(row.as_array().into_iter().flatten()).map(|(name, cell)| ((*name).to_string(), safe(cell))).collect())).collect()
}

fn is_type(id: &str, kind: &str) -> bool {
    id.to_ascii_lowercase().contains(&format!("/providers/{kind}/"))
}

impl Reader<'_> {
    /// Where the logs of the target are: the target itself, or the workspace of a container app.
    async fn log_place(&self, target: &str) -> Result<String, String> {
        let ids = self.real_ids(&[target]).await;
        let holds_logs = |id: &&String| is_type(id, "microsoft.operationalinsights/workspaces") || is_type(id, "microsoft.insights/components");
        let places: Vec<&String> = ids.iter().filter(holds_logs).collect();
        if let [one] = places.as_slice() {
            return Ok((*one).clone());
        }
        let several = |ids: &[&String]| format!("several resources have this name, so give the full id of one: {}", ids.iter().take(5).map(|id| id.as_str()).collect::<Vec<_>>().join(" and "));
        if places.len() > 1 {
            return Err(several(&places));
        }
        let apps: Vec<&String> = ids.iter().filter(|id| is_type(id, "microsoft.app/containerapps") || is_type(id, "microsoft.app/managedenvironments")).collect();
        match apps.as_slice() {
            [] if ids.is_empty() => Err(format!("no observed resource has the name {target}")),
            [] => ids.first().cloned().ok_or_else(|| format!("no observed resource has the name {target}")),
            [app] => {
                let app = app.replace('\'', "");
                let found = self
                    .fixed(&format!(
                        "resources | where type =~ 'microsoft.app/managedenvironments' | extend env = tolower(id), customer = tostring(properties.appLogsConfiguration.logAnalyticsConfiguration.customerId) \
                         | join kind=leftouter (resources | where type =~ 'microsoft.app/containerapps' and id =~ '{app}' | project app = id, env = tolower(tostring(properties.managedEnvironmentId))) on env \
                         | where id =~ '{app}' or isnotempty(app) | where isnotempty(customer) \
                         | join kind=inner (resources | where type =~ 'microsoft.operationalinsights/workspaces' | project workspace = id, customer = tostring(properties.customerId)) on customer | project workspace"
                    ))
                    .await?;
                found.first().and_then(|row| row["workspace"].as_str()).map(String::from).ok_or_else(|| format!("no observed workspace keeps the logs of {target}. Its environment may send them elsewhere"))
            }
            many => Err(several(many)),
        }
    }

    pub(super) async fn free_query(&self, read: &Value) -> Result<Found, String> {
        let place = self.log_place(read["target"].as_str().unwrap_or("")).await?;
        // The name was looked up inside the observed scope. The id is checked once more, because it is sent.
        checked_read(&json!({"kind": "query", "target": place}), self.scope)?;
        let (from, to) = period(read["hours"].as_i64().unwrap_or(24));
        let query = match read["query"].as_str().unwrap_or("") {
            "" if is_type(&place, "microsoft.insights/components") => TABLES_OF_A_COMPONENT.to_string(),
            "" => TABLES.to_string(),
            query => format!("{query}\n| take {TAKEN}"),
        };
        let answer = crate::azure_log_observer::lines::query_one(&place, &query, &from, &to).await?;
        let mut rows = rows_of(&answer);
        let cut = rows.len() >= TAKEN;
        rows.truncate(MAX_ROWS);
        let mut found = Found::of_rows(&rows, rows.len());
        found.lines.insert(0, format!("{} from {from} to {to}, {}{} rows", last_part(&place), if cut { "more than " } else { "" }, rows.len()));
        if cut {
            found.notes.push(format!("the query gives more than {MAX_ROWS} rows, so count or rank in the query"));
        }
        if !answer["error"].is_null() {
            found.notes.push(String::from("Azure gave only a part of the result, so narrow the period"));
        }
        Ok(found)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_has_the_names_of_its_columns_and_no_secret() {
        let answer = json!({"tables": [{"columns": [{"name": "Name"}, {"name": "Count"}], "rows": [["login password=hunter2", 3]]}]});
        let rows = rows_of(&answer);
        assert_eq!(rows[0]["Count"], 3);
        assert!(!rows[0]["Name"].as_str().unwrap().contains("hunter2"), "{rows:?}");
        assert!(rows_of(&json!({})).is_empty());
    }
}
