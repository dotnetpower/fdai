//! PostgreSQL integration tests for the direction in which impact spreads.
#![allow(clippy::expect_used, clippy::panic)]

use super::*;
use fdai_http_runtime::pg_adapter::{PgConnectionConfig, PgWireClient};

const DSN_ENV: &str = "FDAI_VALIDATION_DATABASE_URL";

/// Uses its own connection, because the shared pool may send a statement twice.
async fn run(config: &PgConnectionConfig, sql: &str) {
    let mut client = PgWireClient::connect(config).await.expect("connect");
    let result = client.simple_query(sql).await;
    let _ = client.terminate().await;
    result.unwrap_or_else(|e| panic!("{e}: {sql}"));
}

/// Create a database with the given `name type` resources and `from link to` links.
async fn graph(name: &str, resources: &[&str], links: &[&str]) -> (PgConnectionConfig, String, DbHandle) {
    let dsn = std::env::var(DSN_ENV)
        .unwrap_or_else(|_| panic!("{DSN_ENV} is not set: this test needs a disposable server"));
    let server = PgConnectionConfig::from_dsn(&dsn).expect("valid DSN");
    let database = format!("fdai_impact_test_{}_{name}", std::process::id());
    run(&server, &format!("CREATE DATABASE {database} TEMPLATE template0")).await;
    let (base, params) = dsn.split_once('?').unwrap_or((dsn.as_str(), ""));
    let (authority, _) = base.rsplit_once('/').expect("DSN names a database");
    let dsn = format!("{authority}/{database}?{params}");
    let config = PgConnectionConfig::from_dsn(&dsn).expect("valid DSN");
    run(
        &config,
        "CREATE TABLE ontology_resource (id text PRIMARY KEY, object_type text NOT NULL, \
           properties jsonb NOT NULL, revision bigint DEFAULT 1); \
         CREATE TABLE ontology_link (from_id text, link_type text, to_id text)",
    )
    .await;
    for resource in resources {
        let (id, kind) = resource.split_once(' ').expect("name and type");
        run(
            &config,
            &format!(
                "INSERT INTO ontology_resource VALUES ('scope-1/{id}', 'Resource', \
                 jsonb_build_object('name', '{id}', 'type', '{kind}'))"
            ),
        )
        .await;
    }
    for link in links {
        let [from, link_type, to] = link.split(' ').collect::<Vec<_>>()[..] else {
            panic!("three words expected: {link}");
        };
        run(
            &config,
            &format!("INSERT INTO ontology_link VALUES ('scope-1/{from}', '{link_type}', 'scope-1/{to}')"),
        )
        .await;
    }
    (server, database, DbHandle::from_dsn_opt(Some(&dsn), false))
}

/// `name@hop` of everything that a change of `target` affects.
async fn affected(db: &DbHandle, target: &str) -> String {
    let result = fetch_blast_radius(db, Some(&format!("scope-1/{target}")), Some(3)).await;
    assert_eq!(result["measurement_status"], "measured", "{result}");
    assert_eq!(result["target"], target);
    let mut names: Vec<String> = result["affected_resources"]
        .as_array()
        .expect("list")
        .iter()
        .map(|r| format!("{}@{}", r["name"].as_str().unwrap_or(""), r["hop"]))
        .collect();
    assert_eq!(result["total_affected"], names.len());
    names.sort();
    names.join(" ")
}

const WORKLOAD: &[&str] = &[
    "rg resource-group",
    "app1 compute.container-app",
    "app2 compute.container-app",
    "acr container-registry",
    "law log-workspace",
    "id1 managed-identity",
    "ra1 authorization.role-assignment",
    "kv secret-store",
    "pe network.private-endpoint",
    "snet network.subnet",
    "nsg network.nsg",
    "nic network.nic",
    "vm compute.vm",
    "agw network.application-gateway",
];

const WORKLOAD_LINKS: &[&str] = &[
    "rg contains app1",
    "rg contains acr",
    "app1 depends_on acr",
    "app2 depends_on acr",
    "app1 emits_to law",
    "app2 emits_to law",
    "app1 depends_on id1",
    "app1 depends_on kv",
    "ra1 attached_to id1",
    "ra1 authorization_targets kv",
    "ra1 authorization_targets rg",
    "pe attached_to kv",
    "pe attached_to snet",
    "snet attached_to nsg",
    "nic attached_to snet",
    "nic attached_to vm",
    "vm attached_to nic",
    "agw routes_to app2",
    "agw attached_to snet",
];

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn impact_spreads_only_to_what_a_change_can_break() {
    let (server, database, db) = graph("spread", WORKLOAD, WORKLOAD_LINKS).await;
    let mut seen = Vec::new();
    for target in ["app1", "app2", "acr", "law", "id1", "ra1", "kv", "pe", "nsg", "vm", "rg"] {
        seen.push(format!("{target}: {}", affected(&db, target).await));
    }
    let default = fetch_blast_radius(&db, None, Some(1)).await;
    let twin = crate::repos::labs::fetch_twin_target_blast_radius(&db, "ACR").await;
    let unknown = crate::repos::labs::fetch_twin_target_blast_radius(&db, "ac").await;
    drop(db);
    run(&server, &format!("DROP DATABASE {database} WITH (FORCE)")).await;

    assert_eq!(
        seen,
        [
            // A workload does not affect the shared services that it uses, nor their other users.
            "app1: ",
            "app2: agw@1",
            "acr: agw@2 app1@1 app2@1",
            "law: agw@2 app1@1 app2@1",
            "id1: app1@1",
            // The permissions of the identity change, not the vault that they open.
            "ra1: app1@2 id1@1",
            "kv: app1@1 pe@1",
            "pe: app1@2 kv@1",
            "nsg: agw@2 app2@3 kv@3 nic@2 pe@2 snet@1 vm@3",
            "vm: nic@1",
            "rg: acr@1 app1@1 app2@2 agw@3",
        ]
        .map(|line| {
            let (target, list) = line.split_once(": ").expect("target");
            let mut names: Vec<&str> = list.split(' ').collect();
            names.sort_unstable();
            format!("{target}: {}", names.join(" "))
        })
    );
    // Without a target, the resource with the most direct effects is shown.
    assert_eq!(default["target"], "snet");
    assert_eq!(default["hop_1"], 3);
    assert_eq!(default["candidates"][0]["degree"], 3);

    let twin = twin.expect("twin target");
    assert_eq!(twin.direct_links, 2);
    let nodes: Vec<_> = twin.two_hop_nodes.iter().map(|n| (n.label.as_str(), n.hop)).collect();
    assert_eq!(nodes, [("app1", 1), ("app2", 1), ("agw", 2)]);
    assert!(unknown.is_none(), "a partial name is no target");
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn records_about_a_resource_do_not_connect_unrelated_resources() {
    let (server, database, db) = graph(
        "records",
        &["a compute.vm", "b compute.vm", "incident incident", "v1 network.vnet", "v2 network.vnet"],
        &[
            "incident incident_affects_resource a",
            "incident incident_affects_resource b",
            "v1 peered_with v2",
        ],
    )
    .await;
    let seen = [affected(&db, "a").await, affected(&db, "v1").await, affected(&db, "v2").await];
    drop(db);
    run(&server, &format!("DROP DATABASE {database} WITH (FORCE)")).await;
    assert_eq!(seen, ["", "v2@1", "v1@1"]);
}
