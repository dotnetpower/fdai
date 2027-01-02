// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! One KQL query in a database of an observed Azure Data Explorer cluster. The service is asked to refuse every
//! change, every other cluster and every address outside, so the query only reads this one database.

use super::*;
use crate::azure_log_observer::{http_json_request, AzureLogObserverState, CachedToken};
use std::sync::OnceLock;

const AUDIENCE: &str = "https://kusto.kusto.windows.net";
const CLUSTER_API: &str = "2023-08-15";
const TAKEN: usize = MAX_ROWS + 1;
const MOST_DATABASES: usize = 8;
const TABLES: &str = ".show tables details | project TableName, TotalRowCount, TotalOriginalSize, MaxExtentsCreationTime | order by TotalRowCount desc | take 60";
const KIND: &str = "/microsoft.kusto/clusters/";

/// The first table of an answer as rows with the names of their columns.
fn rows_of(answer: &Value) -> Vec<Value> {
    let table = &answer["Tables"][0];
    let columns: Vec<Value> = table["Columns"].as_array().into_iter().flatten().map(|one| json!({"name": one["ColumnName"]})).collect();
    free_query::rows_of(&json!({"tables": [{"columns": columns, "rows": table["Rows"]}]}))
}

/// The error in the words of the service, with what helps to correct it.
fn said(why: &str) -> String {
    let words: String = why.replace("\\r\\n", " ").replace("\\n", " ").chars().take(400).collect();
    let hint = if why.contains("Failed to resolve table") || why.contains("SEM0100") { ". Without \"query\" the tables are listed, and \"T | getschema\" gives the columns of one" } else { "" };
    format!("{words}{hint}")
}

fn is_refused(why: &str) -> bool {
    why.starts_with("http 401") || why.starts_with("http 403") || why.contains("is not authorized")
}

impl Reader<'_> {
    async fn ask_kusto(&self, origin: &str, place: &str, database: &str, text: &str) -> Result<Value, String> {
        static TOKEN: OnceLock<RwLock<Option<CachedToken>>> = OnceLock::new();
        let token = AzureLogObserverState::acquire_cached_token(TOKEN.get_or_init(|| RwLock::new(None)), AUDIENCE, false).await.map_err(|_| String::from("Azure gave no access to Data Explorer"))?;
        let options = json!({
            "request_readonly": true, "request_readonly_hardline": true, "request_remote_entities_disabled": true, "request_external_data_disabled": true,
            "request_external_table_disabled": true, "request_callout_disabled": true, "request_sandboxed_execution_disabled": true, "request_impersonation_disabled": true,
            "servertimeout": "00:00:18", "truncationmaxrecords": TAKEN, "notruncation": false,
        });
        let body = json!({"db": database, "csl": text, "properties": {"Options": options}}).to_string();
        http_json_request(Method::POST, &format!("{origin}/v1/rest/{place}"), &token, Some(body)).await
    }

    pub(super) async fn kusto(&self, read: &Value) -> Result<Found, String> {
        let id = self.one_target(read, &[KIND], "an Azure Data Explorer cluster").await?;
        let cluster = id.split('/').take(9).collect::<Vec<_>>().join("/");
        let paths = (format!("{cluster}?api-version={CLUSTER_API}"), format!("{cluster}/databases?api-version={CLUSTER_API}"));
        let (own, list) = tokio::join!(self.get(&paths.0), self.get(&paths.1));
        let (own, list) = (own?, list?);
        let name = last_part(&cluster);
        let state = own["properties"]["state"].as_str().unwrap_or("unknown");
        if state != "Running" {
            return Ok(Found { lines: vec![format!("the cluster {name} is {state}, so it answers no query")], total: 1, ..Found::default() });
        }
        let origin = own["properties"]["uri"].as_str().unwrap_or("").trim_end_matches('/');
        let known: Vec<&str> = list["value"].as_array().into_iter().flatten().filter_map(|one| one["name"].as_str()).map(last_part).collect();
        let (database, query) = (read["database"].as_str().unwrap_or(""), read["query"].as_str().unwrap_or(""));
        let chosen = match (database, known.as_slice()) {
            ("", [only]) => Some(*only),
            ("", _) => None,
            (asked, all) => Some(*all.iter().find(|one| one.eq_ignore_ascii_case(asked)).ok_or_else(|| format!("{name} has no database {asked}. It has: {}", all.join(", ")))?),
        };
        let refused = |why: String| {
            if is_refused(&why) {
                crate::denied_reads::note_data_explorer(&cluster, self.token);
                return format!("FDAI may not read the data in {name}. It needs the role {} of this cluster", crate::denied_reads::OF_DATA_EXPLORER);
            }
            if why.contains("transport error") || why.contains("timed out") {
                return format!("{name} was not reached. A firewall may block *.kusto.windows.net, or the cluster takes only private connections");
            }
            said(&why)
        };
        if query.is_empty() {
            let asked: Vec<&str> = chosen.map_or_else(|| known.iter().copied().take(MOST_DATABASES).collect(), |one| vec![one]);
            let answers = futures_util::future::join_all(asked.iter().map(|one| self.ask_kusto(origin, "mgmt", one, TABLES))).await;
            let mut found = Found { lines: vec![format!("cluster {name}, {} databases: {}", known.len(), known.join(", "))], total: known.len(), ..Found::default() };
            for (one, answer) in asked.iter().zip(answers) {
                match answer.map_err(refused) {
                    Ok(answer) => {
                        let rows = rows_of(&answer);
                        found.lines.push(format!("database {one}, {} tables", rows.len()));
                        found.lines.extend(row_lines(&rows, MAX_CHARS / asked.len().max(1)).0);
                    }
                    Err(why) => return Err(why),
                }
            }
            found.notes.push(String::from("the service counts rows and sizes some time after data arrived, so 0 does not prove an empty table. \"T | count\" does"));
            return Ok(found);
        }
        let Some(chosen) = chosen else {
            return Err(format!("name one \"database\" of {name}: {}", known.join(", ")));
        };
        let answer = self.ask_kusto(origin, "query", chosen, &format!("{query}\n| take {TAKEN}")).await.map_err(refused)?;
        let mut rows = rows_of(&answer);
        let cut = rows.len() >= TAKEN;
        rows.truncate(MAX_ROWS);
        let mut found = Found::of_rows(&rows, rows.len());
        found.lines.insert(0, format!("database {chosen} of {name}, {}{} rows", if cut { "more than " } else { "" }, rows.len()));
        if cut {
            found.notes.push(format!("the query gives more than {MAX_ROWS} rows, so count or rank in the query"));
        }
        Ok(found)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_get_their_names_and_hide_secrets() {
        let answer = json!({"Tables": [{"Columns": [{"ColumnName": "Name"}, {"ColumnName": "n"}], "Rows": [["password=abc12345", 3]]}]});
        let rows = rows_of(&answer);
        assert!(rows[0]["n"] == 3 && !rows[0]["Name"].as_str().unwrap().contains("abc12345"));
    }

    #[test]
    fn a_refusal_is_told_from_a_wrong_query() {
        assert!(is_refused("http 403: Principal 'aadapp=x' is not authorized to read database 'd'") && !is_refused("http 400: Semantic error: SEM0100"));
        assert!(said("http 400: Semantic error: SEM0100: 'where' operator: Failed to resolve column").contains("getschema"));
    }
}
