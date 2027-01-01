// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Disposable PostgreSQL graphs for the `pg_tests` modules.
#![allow(clippy::expect_used, clippy::panic)]

use crate::db::DbHandle;
use fdai_http_runtime::pg_adapter::{PgConnectionConfig, PgWireClient};

const DSN_ENV: &str = "FDAI_VALIDATION_DATABASE_URL";

/// Uses its own connection, because the shared pool may send a statement twice.
async fn run(config: &PgConnectionConfig, sql: &str) {
    let mut client = PgWireClient::connect(config).await.expect("connect");
    let result = client.simple_query(sql).await;
    let _ = client.terminate().await;
    result.unwrap_or_else(|e| panic!("{e}: {sql}"));
}

pub(crate) struct TestGraph {
    server: PgConnectionConfig,
    config: PgConnectionConfig,
    database: String,
    dsn: String,
    pub(crate) db: DbHandle,
}

impl TestGraph {
    /// Create a database with the given `name type` resources and `from link to` links.
    pub(crate) async fn create(name: &str, resources: &[&str], links: &[&str]) -> Self {
        let dsn = std::env::var(DSN_ENV)
            .unwrap_or_else(|_| panic!("{DSN_ENV} is not set: this test needs a disposable server"));
        let server = PgConnectionConfig::from_dsn(&dsn).expect("valid DSN");
        let database = format!("fdai_graph_test_{}_{name}", std::process::id());
        run(&server, &format!("CREATE DATABASE {database} TEMPLATE template0")).await;
        let (base, params) = dsn.split_once('?').unwrap_or((dsn.as_str(), ""));
        let (authority, _) = base.rsplit_once('/').expect("DSN names a database");
        let dsn = format!("{authority}/{database}?{params}");
        let graph = Self {
            server,
            config: PgConnectionConfig::from_dsn(&dsn).expect("valid DSN"),
            database,
            db: DbHandle::from_dsn_opt(Some(&dsn), false),
            dsn,
        };
        graph
            .run(
                "CREATE TABLE ontology_resource (id text PRIMARY KEY, object_type text NOT NULL, \
                   properties jsonb NOT NULL, revision bigint DEFAULT 1, \
                   updated_at timestamptz NOT NULL DEFAULT now()); \
                 CREATE TABLE ontology_link (from_id text, link_type text, to_id text, properties jsonb DEFAULT '{}'); \
                 CREATE INDEX ON ontology_link (from_id); \
                 CREATE INDEX ON ontology_link (to_id); \
                 CREATE TABLE ontology_topology_bitemporal (source_ref text, target_ref text, \
                   relation_type text, unless_inhibitors jsonb, graph_generation bigint, \
                   recorded_at timestamptz, valid_to timestamptz); \
                 CREATE TABLE ontology_finding (id bigserial, rule_id text, resource_ref text, \
                   severity text, state text, detected_at timestamptz)",
            )
            .await;
        for resource in resources {
            let (id, kind) = resource.split_once(' ').expect("name and type");
            graph
                .run(&format!(
                    "INSERT INTO ontology_resource VALUES ('scope-1/{id}', 'Resource', \
                     jsonb_build_object('name', '{id}', 'type', '{kind}'))"
                ))
                .await;
        }
        for link in links {
            let [from, link_type, to] = link.split(' ').collect::<Vec<_>>()[..] else {
                panic!("three words expected: {link}");
            };
            graph
                .run(&format!(
                    "INSERT INTO ontology_link VALUES ('scope-1/{from}', '{link_type}', 'scope-1/{to}')"
                ))
                .await;
        }
        graph
    }

    pub(crate) async fn run(&self, sql: &str) {
        run(&self.config, sql).await;
    }

    /// A handle to the same database that may write.
    pub(crate) fn writable(&self) -> DbHandle {
        DbHandle::from_dsn_opt(Some(&self.dsn), true)
    }

    /// Drop the database. Call this before the assertions, so that a failure leaves nothing.
    pub(crate) async fn remove(self) {
        let Self { server, database, db, .. } = self;
        drop(db);
        run(&server, &format!("DROP DATABASE {database} WITH (FORCE)")).await;
    }
}
