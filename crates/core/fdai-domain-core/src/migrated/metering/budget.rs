use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

pub const MAX_TRACKED_CORRELATIONS: i64 = 1024;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ModelBudget {
    pub max_calls_per_correlation: i64,
    pub max_cost_microusd_per_correlation: Option<i64>,
    pub max_calls_total: Option<i64>,
    pub max_cost_microusd_total: Option<i64>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BudgetSpend {
    pub calls: i64,
    pub cost_microusd: i64,
}

pub const LEDGER_CURRENCY: &str = "USD";
pub trait BudgetLedger {
    fn reserve(&self, correlation_id: String, calls: i64, cost_microusd: i64) -> bool;
    fn allows(&self, correlation_id: String) -> bool;
    fn charge(&self, correlation_id: String, calls: i64, cost_microusd: i64);
    fn spend(&self, correlation_id: String) -> BudgetSpend;
}

#[derive(Clone, Debug, Default)]
struct LedgerMapState {
    total: BudgetSpend,
    per_correlation: BTreeMap<String, BudgetSpend>,
}

#[derive(Clone, Debug)]
pub struct InMemoryBudgetLedger {
    pub initialized: bool,
    budget_cfg: ModelBudget,
    state: Arc<Mutex<LedgerMapState>>,
}

impl Default for InMemoryBudgetLedger {
    fn default() -> Self {
        Self {
            initialized: false,
            budget_cfg: ModelBudget::default(),
            state: Arc::new(Mutex::new(LedgerMapState::default())),
        }
    }
}

impl PartialEq for InMemoryBudgetLedger {
    fn eq(&self, other: &Self) -> bool {
        self.initialized == other.initialized && self.budget_cfg == other.budget_cfg
    }
}

impl Eq for InMemoryBudgetLedger {}

impl InMemoryBudgetLedger {
    #[must_use]
    pub fn with_budget(budget: ModelBudget) -> Self {
        Self {
            initialized: true,
            budget_cfg: budget,
            state: Arc::new(Mutex::new(LedgerMapState::default())),
        }
    }

    #[must_use]
    pub fn budget(&self) -> ModelBudget {
        if !self.initialized {
            return Default::default();
        }
        self.budget_cfg.clone()
    }

    pub async fn reserve(
        &self,
        correlation_id: String,
        calls: i64,
        cost_microusd: i64,
    ) -> Result<bool, &'static str> {
        if calls < 0 || cost_microusd < 0 {
            return Err("model budget charges MUST be non-negative");
        }
        if !self.initialized {
            return Ok(false);
        }
        let Ok(mut st) = self.state.lock() else {
            return Ok(false);
        };
        if !fits_under_budget(&self.budget_cfg, &st, &correlation_id, calls, cost_microusd) {
            return Ok(false);
        }
        apply_spend_locked(&mut st, correlation_id, calls, cost_microusd);
        Ok(true)
    }

    pub async fn allows(&self, correlation_id: String) -> bool {
        self.fits(correlation_id, 1, 0)
    }

    #[must_use]
    pub fn fits(&self, correlation_id: String, calls: i64, cost_microusd: i64) -> bool {
        if !self.initialized || calls < 0 || cost_microusd < 0 {
            return false;
        }
        let Ok(st) = self.state.lock() else {
            return false;
        };
        fits_under_budget(&self.budget_cfg, &st, &correlation_id, calls, cost_microusd)
    }

    pub async fn charge(
        &self,
        correlation_id: String,
        calls: i64,
        cost_microusd: i64,
    ) -> Result<(), &'static str> {
        if calls < 0 || cost_microusd < 0 {
            return Err("model budget charges MUST be non-negative");
        }
        if !self.initialized {
            return Ok(());
        }
        if let Ok(mut st) = self.state.lock() {
            apply_spend_locked(&mut st, correlation_id, calls, cost_microusd);
        }
        Ok(())
    }

    pub fn apply(&mut self, correlation_id: String, calls: i64, cost_microusd: i64) {
        if !self.initialized || calls < 0 || cost_microusd < 0 {
            return;
        }
        if let Ok(mut st) = self.state.lock() {
            apply_spend_locked(&mut st, correlation_id, calls, cost_microusd);
        }
    }

    pub async fn spend(&self, correlation_id: String) -> BudgetSpend {
        if !self.initialized {
            return Default::default();
        }
        self.state
            .lock()
            .ok()
            .and_then(|st| st.per_correlation.get(&correlation_id).cloned())
            .unwrap_or_default()
    }
}

fn fits_under_budget(
    cfg: &ModelBudget,
    st: &LedgerMapState,
    correlation_id: &str,
    calls: i64,
    cost_microusd: i64,
) -> bool {
    let cur = st
        .per_correlation
        .get(correlation_id)
        .cloned()
        .unwrap_or_default();
    if cfg.max_calls_per_correlation > 0
        && cur.calls.saturating_add(calls) > cfg.max_calls_per_correlation
    {
        return false;
    }
    if let Some(cap) = cfg.max_cost_microusd_per_correlation {
        if cur.cost_microusd.saturating_add(cost_microusd) > cap {
            return false;
        }
    }
    if let Some(cap) = cfg.max_calls_total {
        if st.total.calls.saturating_add(calls) > cap {
            return false;
        }
    }
    if let Some(cap) = cfg.max_cost_microusd_total {
        if st.total.cost_microusd.saturating_add(cost_microusd) > cap {
            return false;
        }
    }
    true
}

fn apply_spend_locked(
    st: &mut LedgerMapState,
    correlation_id: String,
    calls: i64,
    cost_microusd: i64,
) {
    if st.per_correlation.len() >= (MAX_TRACKED_CORRELATIONS as usize)
        && !st.per_correlation.contains_key(&correlation_id)
    {
        if let Some(oldest) = st.per_correlation.keys().next().cloned() {
            st.per_correlation.remove(&oldest);
        }
    }
    let entry = st.per_correlation.entry(correlation_id).or_default();
    entry.calls = entry.calls.saturating_add(calls);
    entry.cost_microusd = entry.cost_microusd.saturating_add(cost_microusd);
    st.total.calls = st.total.calls.saturating_add(calls);
    st.total.cost_microusd = st.total.cost_microusd.saturating_add(cost_microusd);
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BudgetChargingMeteringSink {
    pub initialized: bool,
}

impl BudgetChargingMeteringSink {
    #[allow(clippy::all, unused_variables, unused_mut)]
    pub async fn record(&self, mut invocation: String) {
        if !self.initialized {
            return;
        }
    }
    #[allow(clippy::all, unused_variables, unused_mut)]
    pub async fn charge(&self, mut invocation: String) {
        if !self.initialized {
            return;
        }
    }
}

#[must_use]
pub fn to_microusd(cost: Option<i64>) -> i64 {
    cost.unwrap_or(0).max(0)
}

pub const PUBLIC_EXPORTS: &[&str] = &[
    "MAX_TRACKED_CORRELATIONS",
    "BudgetChargingMeteringSink",
    "BudgetLedger",
    "BudgetSpend",
    "InMemoryBudgetLedger",
    "ModelBudget",
    "to_microusd",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migrated_in_memory_budget_ledger_enforces_real_caps() {
        let mut ledger = InMemoryBudgetLedger::with_budget(ModelBudget {
            max_calls_per_correlation: 2,
            max_cost_microusd_per_correlation: Some(1_000),
            max_calls_total: Some(3),
            max_cost_microusd_total: Some(2_000),
        });
        assert!(ledger.fits(String::from("c1"), 1, 400));
        ledger.apply(String::from("c1"), 1, 400);
        assert!(ledger.fits(String::from("c1"), 1, 500));
        ledger.apply(String::from("c1"), 1, 500);
        // 3rd call on c1 exceeds max_calls_per_correlation=2
        assert!(!ledger.fits(String::from("c1"), 1, 50));
        // c2 still fits within max_calls_total=3
        assert!(ledger.fits(String::from("c2"), 1, 500));
        ledger.apply(String::from("c2"), 1, 500);
        // 4th total call exceeds max_calls_total=3
        assert!(!ledger.fits(String::from("c3"), 1, 100));
        assert_eq!(to_microusd(Some(1234)), 1234);
        assert_eq!(to_microusd(Some(-50)), 0);
    }
}
