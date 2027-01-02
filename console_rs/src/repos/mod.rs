// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Typed, schema-grounded PostgreSQL repository modules for all Console v1 domains.

pub mod advisor;
pub mod agents;
pub mod change_history;
pub mod change_registration;
pub mod changes;
pub mod chat;
pub mod chat_focus_resolver;
pub mod code_security_enterprise;
pub mod evidence;
pub mod framework_i18n;
pub mod governance;
pub mod labs;
pub mod model_provision_executor;
pub mod operations;
pub mod overview;
pub mod private_aks;
pub(crate) mod recorded_changes;
mod private_aks_commands;
mod direct_change;
pub(crate) mod sample_records;
pub mod private_aks_executor;
pub mod remediation_deadline;
pub mod outside_documents;
pub mod repository_documents;
pub(crate) mod resource_kinds;
pub mod service_health;
pub mod settings;
pub mod vulnerability_package;
#[cfg(test)]
pub(crate) mod test_graph;
