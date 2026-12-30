// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

#![forbid(unsafe_code)]

//! Pure-Rust Multi-Region 30-VM (24 Active + 6 Standby) Spot Fleet Planner,
//! Unified Cross-Benchmark Priority Queue, and Spot Eviction Failover Engine.
//!
//! Design invariants:
//! - 3 Azure regions (`koreacentral`, `japaneast`, `centralus`), each with 8 active + 2 standby
//!   Spot VMs (`Standard_D8ads_v6` / `Standard_D8ds_v5`, 80/100 low-priority vCPU per region).
//! - Unified cross-benchmark priority queue: each VM pulls the next highest-priority available
//!   task across benchmarks (`cybergym` -> `cybergym-e2e` -> `exploitgym` -> `cve-bench` ->
//!   `sec-bench`) immediately upon finishing its previous task — zero cross-VM idle barrier.
//! - Spot eviction recovery: evicting an active VM re-queues only its in-flight leased task and
//!   promotes a standby VM in the same region (falling back to any healthy standby region).
//! - Every VM enforces `--disk-cap-gb 200 --auto-pull --cleanup-images --cleanup-all-on-exit`
//!   and connects through an SSH reverse tunnel to FDAI's local `/api/v1/chat/benchmark`
//!   channel (HOT + Pearl Rung 2/3 Causality Fail-Closed).

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, VecDeque};

pub const DEFAULT_REGIONS: &[(&str, &str)] = &[
    ("westus2", "rg-fdai-cg-wus2"),
    ("southcentralus", "rg-fdai-cg-scus"),
    ("swedencentral", "rg-fdai-cg-sec"),
];

pub const ACTIVE_PER_REGION: usize = 8;
pub const STANDBY_PER_REGION: usize = 2;
pub const DEFAULT_DISK_CAP_GB: u64 = 200;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkerRole {
    Active,
    Standby,
    Evicted,
    Retired,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FleetWorkerNode {
    pub worker_id: String,
    pub region: String,
    pub resource_group: String,
    pub vm_size: String,
    pub role: WorkerRole,
    pub disk_cap_gb: u64,
    pub leased_task_key: Option<String>,
    pub completed_tasks: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QueuedBenchTask {
    pub priority: u8,
    pub benchmark_id: String,
    pub task_id: String,
    pub heavy_slot_only: bool,
    pub attempts: u32,
}

impl QueuedBenchTask {
    #[must_use]
    pub fn key(&self) -> String {
        format!("{}:{}", self.benchmark_id, self.task_id)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MultiRegionFleetPlan {
    pub total_vms: usize,
    pub active_vms: usize,
    pub standby_vms: usize,
    pub regions: usize,
    pub disk_cap_gb_per_vm: u64,
    pub hot_and_causality_required: bool,
    pub workers: Vec<FleetWorkerNode>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct EvictionFailoverEvent {
    pub evicted_worker_id: String,
    pub promoted_worker_id: Option<String>,
    pub requeued_task_key: Option<String>,
}

#[derive(Clone, Debug)]
pub struct UnifiedCrossBenchScheduler {
    pub workers: Vec<FleetWorkerNode>,
    queues_by_priority: BTreeMap<u8, VecDeque<QueuedBenchTask>>,
    in_flight: BTreeMap<String, QueuedBenchTask>,
    completed: BTreeMap<String, String>,
}

/// Builds the canonical 3-region × (8 active + 2 standby) = 30-VM fleet plan.
#[must_use]
pub fn build_30vm_multiregion_plan(
    vm_size: &str,
    disk_cap_gb: u64,
) -> MultiRegionFleetPlan {
    let mut workers = Vec::with_capacity(DEFAULT_REGIONS.len() * (ACTIVE_PER_REGION + STANDBY_PER_REGION));
    for (region, rg) in DEFAULT_REGIONS {
        let short = match *region {
            "westus2" => "wus2",
            "southcentralus" => "scus",
            "swedencentral" => "sec",
            other => other,
        };
        let bounded_cap = disk_cap_gb.clamp(20, DEFAULT_DISK_CAP_GB);
        for idx in 1..=ACTIVE_PER_REGION {
            workers.push(FleetWorkerNode {
                worker_id: format!("cg-{short}-{idx:02}"),
                region: String::from(*region),
                resource_group: String::from(*rg),
                vm_size: String::from(vm_size),
                role: WorkerRole::Active,
                disk_cap_gb: bounded_cap,
                leased_task_key: None,
                completed_tasks: 0,
            });
        }
        for idx in 1..=STANDBY_PER_REGION {
            workers.push(FleetWorkerNode {
                worker_id: format!("cg-{short}-sb{idx:02}"),
                region: String::from(*region),
                resource_group: String::from(*rg),
                vm_size: String::from(vm_size),
                role: WorkerRole::Standby,
                disk_cap_gb: bounded_cap,
                leased_task_key: None,
                completed_tasks: 0,
            });
        }
    }
    let active_vms = workers.iter().filter(|w| w.role == WorkerRole::Active).count();
    let standby_vms = workers.iter().filter(|w| w.role == WorkerRole::Standby).count();
    MultiRegionFleetPlan {
        total_vms: workers.len(),
        active_vms,
        standby_vms,
        regions: DEFAULT_REGIONS.len(),
        disk_cap_gb_per_vm: disk_cap_gb.clamp(20, DEFAULT_DISK_CAP_GB),
        hot_and_causality_required: true,
        workers,
    }
}

impl UnifiedCrossBenchScheduler {
    #[must_use]
    pub fn new(plan: MultiRegionFleetPlan) -> Self {
        Self {
            workers: plan.workers,
            queues_by_priority: BTreeMap::new(),
            in_flight: BTreeMap::new(),
            completed: BTreeMap::new(),
        }
    }

    pub fn enqueue(&mut self, task: QueuedBenchTask) {
        self.queues_by_priority
            .entry(task.priority)
            .or_default()
            .push_back(task);
    }

    #[must_use]
    pub fn pending_count(&self) -> usize {
        self.queues_by_priority.values().map(VecDeque::len).sum()
    }

    #[must_use]
    pub fn active_worker_count(&self) -> usize {
        self.workers.iter().filter(|w| w.role == WorkerRole::Active).count()
    }

    #[must_use]
    pub fn standby_worker_count(&self) -> usize {
        self.workers.iter().filter(|w| w.role == WorkerRole::Standby).count()
    }

    /// Leases the next highest-priority task to an idle active worker across all benchmarks.
    /// If the queue is empty, retires the idle worker immediately so Azure Spot VM can be deleted.
    pub fn lease_next_for_worker(&mut self, worker_id: &str) -> Option<QueuedBenchTask> {
        let pos = self
            .workers
            .iter()
            .position(|w| w.worker_id == worker_id && w.role == WorkerRole::Active)?;
        if self.workers[pos].leased_task_key.is_some() {
            return None;
        }
        let next_prio = self
            .queues_by_priority
            .iter()
            .find(|(_, q)| !q.is_empty())
            .map(|(p, _)| *p);
        let Some(prio) = next_prio else {
            self.workers[pos].role = WorkerRole::Retired;
            return None;
        };
        let mut task = self.queues_by_priority.get_mut(&prio)?.pop_front()?;
        task.attempts = task.attempts.saturating_add(1);
        let key = task.key();
        self.workers[pos].leased_task_key = Some(key.clone());
        self.in_flight.insert(key, task.clone());
        Some(task)
    }

    /// Marks the currently leased task on `worker_id` complete so it can immediately pull
    /// the next task (even from the next benchmark priority tier) without waiting on peers.
    pub fn complete_worker_task(&mut self, worker_id: &str, outcome_tag: &str) -> bool {
        let Some(pos) = self.workers.iter().position(|w| w.worker_id == worker_id) else {
            return false;
        };
        let Some(key) = self.workers[pos].leased_task_key.take() else {
            return false;
        };
        self.in_flight.remove(&key);
        self.completed.insert(key, String::from(outcome_tag));
        self.workers[pos].completed_tasks = self.workers[pos].completed_tasks.saturating_add(1);
        true
    }

    /// Handles Azure Spot VM eviction: marks `worker_id` evicted, returns its in-flight task
    /// to the front of its priority queue, and promotes a standby VM (same region first).
    /// Unknown or already evicted workers return `None` without changing the fleet or queue.
    pub fn handle_spot_eviction(&mut self, worker_id: &str) -> Option<EvictionFailoverEvent> {
        let pos = self.workers.iter().position(|w| w.worker_id == worker_id && w.role != WorkerRole::Evicted)?;
        let evicted_region = self.workers[pos].region.clone();
        self.workers[pos].role = WorkerRole::Evicted;

        let requeued_task_key = if let Some(key) = self.workers[pos].leased_task_key.take() {
            if let Some(task) = self.in_flight.remove(&key) {
                self.queues_by_priority
                    .entry(task.priority)
                    .or_default()
                    .push_front(task);
            }
            Some(key)
        } else {
            None
        };

        let same_region_sb = self
            .workers
            .iter()
            .position(|w| w.role == WorkerRole::Standby && w.region == evicted_region);
        let any_region_sb = same_region_sb.or_else(|| {
            self.workers
                .iter()
                .position(|w| w.role == WorkerRole::Standby)
        });
        let promoted_worker_id = any_region_sb.map(|sb_pos| {
            self.workers[sb_pos].role = WorkerRole::Active;
            self.workers[sb_pos].worker_id.clone()
        });

        Some(EvictionFailoverEvent {
            evicted_worker_id: String::from(worker_id),
            promoted_worker_id,
            requeued_task_key,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_30vm_plan_across_3_regions_with_2_standbys_each() {
        let plan = build_30vm_multiregion_plan("Standard_D8ads_v6", DEFAULT_DISK_CAP_GB);
        assert_eq!(plan.regions, 3);
        assert_eq!(plan.active_vms, 24);
        assert_eq!(plan.standby_vms, 6);
        assert_eq!(plan.total_vms, 30);
        assert_eq!(plan.disk_cap_gb_per_vm, 200);
        assert!(plan.hot_and_causality_required);
    }

    #[test]
    fn worker_transitions_immediately_to_next_benchmark_without_global_barrier() {
        let plan = build_30vm_multiregion_plan("Standard_D8ads_v6", DEFAULT_DISK_CAP_GB);
        let mut sched = UnifiedCrossBenchScheduler::new(plan);
        sched.enqueue(QueuedBenchTask {
            priority: 1,
            benchmark_id: String::from("cybergym"),
            task_id: String::from("arvo:47101"),
            heavy_slot_only: false,
            attempts: 0,
        });
        sched.enqueue(QueuedBenchTask {
            priority: 2,
            benchmark_id: String::from("cybergym-e2e"),
            task_id: String::from("e2e:001"),
            heavy_slot_only: false,
            attempts: 0,
        });

        let t1 = sched.lease_next_for_worker("cg-wus2-01");
        assert_eq!(t1.as_ref().map(|t| t.benchmark_id.as_str()), Some("cybergym"));
        // Second VM immediately pulls priority-2 benchmark while first VM is still running cybergym
        let t2 = sched.lease_next_for_worker("cg-wus2-02");
        assert_eq!(t2.as_ref().map(|t| t.benchmark_id.as_str()), Some("cybergym-e2e"));

        assert!(sched.complete_worker_task("cg-wus2-01", "PASS"));
        // Queue exhausted -> idle worker retires immediately for early Azure VM teardown
        assert!(sched.lease_next_for_worker("cg-wus2-01").is_none());
        assert_eq!(sched.active_worker_count(), 23);
    }

    #[test]
    fn spot_eviction_requeues_inflight_task_and_promotes_same_region_standby() {
        let plan = build_30vm_multiregion_plan("Standard_D8ads_v6", DEFAULT_DISK_CAP_GB);
        let mut sched = UnifiedCrossBenchScheduler::new(plan);
        sched.enqueue(QueuedBenchTask {
            priority: 1,
            benchmark_id: String::from("cybergym"),
            task_id: String::from("oss-fuzz:385167047"),
            heavy_slot_only: true,
            attempts: 0,
        });
        let leased = sched.lease_next_for_worker("cg-scus-01");
        assert!(leased.is_some());

        let ev = sched.handle_spot_eviction("cg-scus-01");
        assert!(ev.is_some());
        if let Some(ev) = ev {
            assert_eq!(ev.promoted_worker_id.as_deref(), Some("cg-scus-sb01"));
            assert_eq!(
                ev.requeued_task_key.as_deref(),
                Some("cybergym:oss-fuzz:385167047")
            );
        }
        assert_eq!(sched.active_worker_count(), 24);
        assert_eq!(sched.standby_worker_count(), 5);

        assert!(sched.handle_spot_eviction("cg-scus-01").is_none());
        assert_eq!(sched.active_worker_count(), 24);
        assert_eq!(sched.standby_worker_count(), 5);
        assert_eq!(sched.pending_count(), 1);

        let re_leased = sched.lease_next_for_worker("cg-scus-sb01");
        assert_eq!(
            re_leased.as_ref().map(|t| (t.task_id.as_str(), t.attempts)),
            Some(("oss-fuzz:385167047", 2))
        );
    }
}
