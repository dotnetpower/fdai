// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The 15 Pantheon agents: who they are, which topics they own, and how they decide.
//!
//! This crate has no I/O. The core service stores and delivers the events, and calls the decision
//! functions here. The console and the documentation tests read the same registry, so there is one
//! source for the agent contract.

pub mod app_size;
pub mod app_version;
pub mod arguments;
pub mod change;
pub mod cost;
pub mod detect;
pub mod event;
pub mod judge;
pub mod learn;
pub mod network_rule;
pub mod objective;
pub mod open_port;
pub mod outlook;
pub mod permission;
pub mod diagnostics;
pub mod proof;
pub mod promotion;
pub mod python_task;
pub mod readiness;
pub mod redundancy;
pub mod revision;
pub mod risk;
pub mod role_grant;
pub mod rule;
pub mod safeguard;
pub mod similar;
pub mod spare_disk;
pub mod spec;
pub mod waf_gateway;
pub mod waf_rules;
pub mod workload;

pub use event::{AgentEvent, NewEvent};
pub use spec::{owner_of, spec_of, AgentName, AgentSpec, Layer, SPECS};
