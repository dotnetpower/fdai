// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Whether the agents can see enough of one resource to change it without a person.

use serde::{Deserialize, Serialize};

/// What is known about each part of the path from a resource to a safe change.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Dimensions {
    /// The inventory holds the resource.
    pub discovery: bool,
    /// The resource sends its logs somewhere, or an observer reads its metrics.
    pub collector_configuration: bool,
    /// A measurement arrived within the last day.
    pub telemetry: bool,
    /// At least one rule judges resources of this type.
    pub detector_binding: bool,
    /// No event of this resource is set aside.
    pub pipeline_coverage: bool,
    /// The safety limits of the actions are loaded.
    pub action_governance: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Readiness {
    Ready,
    /// Settings are visible in the inventory, but the behavior of the resource is not.
    Partial,
    Blocked,
}

impl Dimensions {
    /// The names of the parts that are not there.
    #[must_use]
    pub fn missing(self) -> Vec<&'static str> {
        [
            (self.discovery, "discovery"),
            (self.collector_configuration, "collector_configuration"),
            (self.telemetry, "telemetry"),
            (self.detector_binding, "detector_binding"),
            (self.pipeline_coverage, "pipeline_coverage"),
            (self.action_governance, "action_governance"),
        ]
        .into_iter()
        .filter_map(|(there, name)| (!there).then_some(name))
        .collect()
    }

    #[must_use]
    pub const fn readiness(self) -> Readiness {
        if !(self.discovery
            && self.detector_binding
            && self.pipeline_coverage
            && self.action_governance)
        {
            Readiness::Blocked
        } else if self.collector_configuration && self.telemetry {
            Readiness::Ready
        } else {
            Readiness::Partial
        }
    }
}

impl Readiness {
    /// Whether a change for this goal may start without a person. The effect of a change for
    /// reliability or capacity shows only in measurements.
    #[must_use]
    pub fn allows_auto(self, goal: &str) -> bool {
        match self {
            Self::Ready => true,
            Self::Partial => !matches!(goal, "reliability" | "capacity"),
            Self::Blocked => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_measurements_limit_and_a_missing_rule_blocks() {
        let all = Dimensions {
            discovery: true,
            collector_configuration: true,
            telemetry: true,
            detector_binding: true,
            pipeline_coverage: true,
            action_governance: true,
        };
        assert_eq!(all.readiness(), Readiness::Ready);
        let silent = Dimensions { telemetry: false, ..all }.readiness();
        assert!(silent.allows_auto("security") && !silent.allows_auto("capacity"));
        let unjudged = Dimensions { detector_binding: false, ..all }.readiness();
        assert!(!unjudged.allows_auto("security"));
        assert_eq!(Dimensions::default().readiness(), Readiness::Blocked);
    }
}
