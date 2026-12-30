// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Which Defender for Cloud plans are on, and what they would cost a month. It only reads.
//!
//! The cost is the public list price for the resources that exist now. Plans that are charged by use
//! show the price of one unit, because nobody can know the use before the plan is on.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::BTreeMap;

use fdai_http_runtime::pg_adapter::pg_quote_literal;
use fdai_http_runtime::serde_json::{self, json, Value};

use super::baselines::DAY_MS;
use super::collectors::s;
use super::{MandatoryMonitoringObserverState, MandatoryTelemetrySource};

/// The Console reads this row.
pub(crate) const PLANS_KEY: &str = "runtime:defender-plans";
/// Names a service and two regions, and no customer. Some plans have a price only for a region.
pub(crate) const PRICE_FILTER: &str = "serviceName eq 'Microsoft Defender for Cloud' and priceType eq 'Consumption' \
    and (armRegionName eq 'Global' or armRegionName eq 'eastus')";
const HOURS_A_MONTH: f64 = 730.0;

/// Running instances of what the plans charge for. A machine that is switched off costs nothing.
pub(crate) const ARG_DEFENDER_UNITS_KQL: &str = "\
resources \
| where type in~ ('microsoft.compute/virtualmachines', 'microsoft.compute/virtualmachinescalesets', 'microsoft.web/serverfarms', \
    'microsoft.web/sites', 'microsoft.storage/storageaccounts', 'microsoft.keyvault/vaults', 'microsoft.sql/servers', \
    'microsoft.sql/managedinstances', 'microsoft.dbforpostgresql/flexibleservers', 'microsoft.dbformysql/flexibleservers', \
    'microsoft.synapse/workspaces', 'microsoft.app/containerapps', 'microsoft.containerinstance/containergroups') \
| where tostring(properties.extended.instanceView.powerState.code) !in~ ('PowerState/deallocated', 'PowerState/deallocating') \
| where not(type =~ 'microsoft.web/serverfarms' and tostring(sku.tier) in~ ('Dynamic', 'FlexConsumption')) \
| extend n = iff(type in~ ('microsoft.compute/virtualmachinescalesets', 'microsoft.web/serverfarms'), coalesce(toint(sku.capacity), 1), 1) \
| summarize units = sum(n) by subscriptionId, type = tolower(type)";

#[derive(Clone, Copy)]
enum Unit {
    /// One price for each hour of each of these resources.
    Hourly(&'static [&'static str]),
    /// One price a month for each of these resources.
    Monthly(&'static [&'static str]),
    /// One price for each hour of the subscription.
    Subscription,
    /// The resources that the posture plan charges for, of which it counts some only in part.
    Posture,
    /// Charged by use: the unit people know, and how many units of the price list it holds.
    Use(&'static str, f64),
}

struct Plan {
    name: &'static str,
    /// Product and meter in the public price list.
    price: (&'static str, &'static str),
    unit: Unit,
}

const VM: &str = "microsoft.compute/virtualmachines";
const VMSS: &str = "microsoft.compute/virtualmachinescalesets";
const STORAGE: &str = "microsoft.storage/storageaccounts";
const SQL: &str = "microsoft.sql/servers";
const SQL_MANAGED: &str = "microsoft.sql/managedinstances";
const POSTGRES: &str = "microsoft.dbforpostgresql/flexibleservers";
const MYSQL: &str = "microsoft.dbformysql/flexibleservers";

const PLANS: [Plan; 13] = [
    Plan { name: "AppServices", price: ("Microsoft Defender for App Service", "Standard Node"), unit: Unit::Hourly(&["microsoft.web/serverfarms"]) },
    Plan { name: "Arm", price: ("Microsoft Defender for Resource Manager", "Per node Std Node"), unit: Unit::Subscription },
    Plan { name: "StorageAccounts", price: ("Microsoft Defender for Storage", "Standard Node"), unit: Unit::Hourly(&[STORAGE]) },
    Plan { name: "KeyVaults", price: ("Microsoft Defender for Key Vault", "Per node Std Node"), unit: Unit::Hourly(&["microsoft.keyvault/vaults"]) },
    Plan { name: "AI", price: ("Microsoft Defender for AI Services", "Standard Tokens"), unit: Unit::Use("million_tokens", 1000.0) },
    Plan { name: "VirtualMachines", price: ("Microsoft Defender for Servers", "Standard P2 Node"), unit: Unit::Hourly(&[VM, VMSS]) },
    Plan { name: "CloudPosture", price: ("Microsoft Defender CSPM", "Standard Node"), unit: Unit::Posture },
    Plan { name: "SqlServers", price: ("Microsoft Defender for SQL", "Standard Instance"), unit: Unit::Hourly(&[SQL, SQL_MANAGED]) },
    Plan { name: "OpenSourceRelationalDatabases", price: ("Microsoft Defender for PostgreSQL", "Standard Node"), unit: Unit::Monthly(&[POSTGRES, MYSQL]) },
    Plan { name: "SqlServerVirtualMachines", price: ("Microsoft Defender for SQL", "Standard vCore"), unit: Unit::Use("vcore", HOURS_A_MONTH) },
    Plan { name: "Containers", price: ("Microsoft Defender for Containers", "Standard vCore vCore Pack"), unit: Unit::Use("vcore", HOURS_A_MONTH) },
    Plan { name: "CosmosDbs", price: ("Microsoft Defender for Azure Cosmos DB", "Standard 100 RU/s"), unit: Unit::Use("hundred_ru", HOURS_A_MONTH) },
    Plan { name: "Api", price: ("Defender for APIs", "Per Sub Billing P1 Subscription"), unit: Unit::Use("subscription_from", HOURS_A_MONTH) },
];

/// List price in US dollars. The price for all regions wins over that of one region.
fn list_price(prices: &Value, (product, meter): (&str, &str)) -> Option<f64> {
    let of = |region: &str| {
        prices["Items"].as_array()?.iter().find_map(|item| {
            let is = |field: &str, wanted: &str| item[field].as_str() == Some(wanted);
            let fits = is("productName", product) && is("meterName", meter) && is("armRegionName", region) && is("currencyCode", "USD");
            item["retailPrice"].as_f64().filter(|price| fits && *price > 0.0)
        })
    };
    of("Global").or_else(|| of("eastus"))
}

/// The prices of this module as `plan -> dollars`. `Servers P1` is there too, for who has chosen it.
fn price_table(answer: &Value) -> BTreeMap<String, f64> {
    let known = PLANS.iter().map(|plan| (plan.name, plan.price));
    known
        .chain([("VirtualMachines:P1", ("Microsoft Defender for Servers", "Standard P1 Node"))])
        .filter_map(|(name, price)| Some((name.to_string(), list_price(answer, price)?)))
        .collect()
}

/// Days of a duration such as `P29DT4H`, rounded up. `PT0S` is none.
fn days(duration: &str) -> u64 {
    let rest = duration.strip_prefix('P').unwrap_or_default();
    let (day, time) = rest.split_once('T').unwrap_or((rest, ""));
    let whole = day.trim_end_matches('D').parse().unwrap_or(0);
    let more = time.split(|c: char| !c.is_ascii_digit()).any(|n| n.parse::<u64>().is_ok_and(|n| n > 0));
    whole + u64::from(more)
}

fn cents(dollars: f64) -> f64 {
    (dollars * 100.0).round() / 100.0
}

/// One entry for each plan, with one row for each subscription whose plans Azure told.
/// `counted` is `None` when the resources could not be counted, and then no cost is shown.
fn build_plans(rows: &[Value], counted: Option<&[Value]>, prices: &BTreeMap<String, f64>, needed: &[String]) -> Vec<Value> {
    let mut units: BTreeMap<(String, String), f64> = BTreeMap::new();
    for row in counted.unwrap_or_default() {
        *units.entry((s(row, "subscriptionId").to_ascii_lowercase(), s(row, "type"))).or_default() += row["units"].as_f64().unwrap_or(0.0);
    }
    let count = |sub: &str, kinds: &[&str]| -> f64 { kinds.iter().filter_map(|k| units.get(&(sub.to_string(), (*k).to_string()))).sum() };
    PLANS
        .iter()
        .filter_map(|plan| {
            let of_plan: BTreeMap<String, &Value> = rows
                .iter()
                .filter(|r| s(r, "name").eq_ignore_ascii_case(plan.name) && !s(r, "subscriptionId").is_empty())
                .map(|r| (s(r, "subscriptionId").to_ascii_lowercase(), r))
                .collect();
            if of_plan.is_empty() {
                return None;
            }
            let price = prices.get(plan.name).copied();
            let lines: Vec<Value> = of_plan
                .into_iter()
                .map(|(sub, row)| {
                    let on = s(row, "tier").eq_ignore_ascii_case("standard");
                    let sub_plan = s(row, "subPlan");
                    let by_use = on && ["PerTransaction", "PerApiCall"].contains(&sub_plan.as_str());
                    let price = if on && sub_plan == "P1" { prices.get("VirtualMachines:P1").copied() } else { price };
                    let (amount, hours) = match plan.unit {
                        Unit::Hourly(kinds) => (Some(count(&sub, kinds)), HOURS_A_MONTH),
                        Unit::Monthly(kinds) => (Some(count(&sub, kinds)), 1.0),
                        Unit::Subscription => (Some(1.0), HOURS_A_MONTH),
                        Unit::Posture => {
                            let whole = count(&sub, &[VM, VMSS, STORAGE, SQL, POSTGRES, MYSQL, "microsoft.synapse/workspaces"]);
                            let sites = count(&sub, &["microsoft.web/sites"]) / 8.0;
                            let containers = count(&sub, &["microsoft.app/containerapps", "microsoft.containerinstance/containergroups"]) / 2.0;
                            (Some(whole + (sites + containers).ceil()), HOURS_A_MONTH)
                        }
                        Unit::Use(..) => (None, 1.0),
                    };
                    let amount = amount.filter(|_| !by_use && (counted.is_some() || matches!(plan.unit, Unit::Subscription)));
                    let mut line = json!({ "id": sub, "on": on });
                    let mut put = |field: &str, value: Option<Value>| {
                        if let Some(value) = value {
                            line[field] = value;
                        }
                    };
                    put("units", amount.map(|n| json!(n)));
                    put("usd", amount.zip(price).map(|(n, p)| json!(cents(n * p * hours))));
                    put("trial_days", Some(days(&s(row, "trial"))).filter(|d| *d > 0).map(|d| json!(d)));
                    put("sub_plan", Some(sub_plan).filter(|p| !p.is_empty()).map(|p| json!(p)));
                    put("by_use", by_use.then_some(json!(true)));
                    put("scans_uploads", (on && s(row, "scans").eq_ignore_ascii_case("true")).then_some(json!(true)));
                    line
                })
                .collect();
            let (unit, many) = match plan.unit {
                Unit::Use(unit, many) => (unit, many),
                Unit::Subscription => ("subscription", HOURS_A_MONTH),
                Unit::Monthly(_) => ("resource", 1.0),
                Unit::Hourly(_) | Unit::Posture => ("resource", HOURS_A_MONTH),
            };
            Some(json!({
                "name": plan.name,
                "needed": needed.iter().any(|n| n.eq_ignore_ascii_case(plan.name)),
                "unit": unit,
                "unit_usd": price.map(|p| cents(p * many)),
                "subscriptions": lines,
            }))
        })
        .collect()
}

/// Asked twice, because the first request after a start can run out of time.
async fn read_prices(src: &dyn MandatoryTelemetrySource, limit: std::time::Duration) -> Result<BTreeMap<String, f64>, String> {
    let mut why = String::new();
    for _ in 0..2 {
        match tokio::time::timeout(limit, src.list_prices(PRICE_FILTER)).await {
            Ok(Ok(answer)) => {
                let table = price_table(&answer);
                if !table.is_empty() {
                    return Ok(table);
                }
                why = String::from("no known plan in it");
            }
            Ok(Err(error)) => why = error,
            Err(_) => why = String::from("no answer in time"),
        }
    }
    Err(why)
}

impl MandatoryMonitoringObserverState {
    /// Keeps the picture for the Console. A reading that fails leaves the earlier one, with its time.
    pub(crate) async fn keep_defender_plans(&self, src: &dyn MandatoryTelemetrySource, subs: &[String], rows: &[Value], now_ms: i64) {
        if rows.is_empty() {
            return;
        }
        let limit = std::time::Duration::from_secs(20);
        let counted = tokio::time::timeout(limit, src.query_resource_graph(subs, ARG_DEFENDER_UNITS_KQL)).await;
        let counted = counted.ok().and_then(Result::ok);
        let mut kept = self.defender_prices.lock().await;
        if now_ms.saturating_sub(kept.0) >= DAY_MS {
            match read_prices(src, limit).await {
                Ok(table) => *kept = (now_ms, table),
                Err(why) => eprintln!("[defender-plans] the Azure price list was not read: {why}"),
            }
        }
        let told: std::collections::BTreeSet<String> = rows.iter().map(|r| s(r, "subscriptionId").to_ascii_lowercase()).collect();
        let unread: Vec<String> = subs.iter().map(|id| id.trim().to_ascii_lowercase()).filter(|id| !told.contains(id)).collect();
        let picture = json!({
            "read_at_ms": now_ms,
            "prices_at_ms": (kept.0 > 0).then_some(kept.0),
            "unread": unread,
            "plans": build_plans(rows, counted.as_deref(), &kept.1, &self.policy().required_defender_plans),
        });
        drop(kept);
        if let Ok(text) = serde_json::to_string(&picture) {
            let sql = format!(
                "INSERT INTO state_kv (key, value, updated_at) VALUES ('{PLANS_KEY}', {}::jsonb, now()) \
                 ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = now();",
                pg_quote_literal(&text)
            );
            // Only this picture is missing then. No alert depends on it.
            let _ = self.persistence.execute_upserts(&[sql]).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn price(product: &str, meter: &str, region: &str, usd: f64) -> Value {
        json!({ "productName": product, "meterName": meter, "armRegionName": region, "currencyCode": "USD", "retailPrice": usd })
    }

    #[test]
    fn a_plan_costs_its_list_price_for_the_resources_that_exist() {
        let prices = price_table(&json!({ "Items": [
            price("Microsoft Defender for Storage", "Standard Node", "eastus", 9.0),
            price("Microsoft Defender for Storage", "Standard Node", "Global", 0.0134),
            price("Microsoft Defender for Key Vault", "Per node Std Node", "eastus", 0.00034),
            price("Microsoft Defender for Key Vault", "Per node Trial Node", "eastus", 0.0),
            price("Microsoft Defender for Resource Manager", "Per node Std Node", "eastus", 0.0069),
            price("Microsoft Defender for Servers", "Standard P1 Node", "Global", 0.00672),
            price("Microsoft Defender for Servers", "Standard P2 Node", "Global", 0.02),
            price("Microsoft Defender for AI Services", "Standard Tokens", "Global", 0.0008),
        ]}));
        let plan = |sub: &str, name: &str, tier: &str, sub_plan: &str, trial: &str| {
            json!({ "subscriptionId": sub, "name": name, "tier": tier, "subPlan": sub_plan, "trial": trial, "scans": "" })
        };
        let rows = [
            plan("SUB-1", "StorageAccounts", "Free", "", "P30D"),
            plan("sub-2", "StorageAccounts", "Standard", "PerTransaction", "PT0S"),
            plan("sub-1", "KeyVaults", "Standard", "PerKeyVault", "P11DT3H"),
            plan("sub-1", "Arm", "Free", "", "P30D"),
            plan("sub-1", "VirtualMachines", "Standard", "P1", "PT0S"),
            plan("sub-2", "VirtualMachines", "Free", "", "P30D"),
            plan("sub-1", "AI", "Free", "", "P30D"),
            plan("sub-1", "Dns", "Free", "", "P30D"),
        ];
        let unit = |sub: &str, kind: &str, n: u32| json!({ "subscriptionId": sub, "type": kind, "units": n });
        let counted = [unit("sub-1", STORAGE, 3), unit("sub-2", STORAGE, 4), unit("sub-1", VM, 2), unit("sub-2", VMSS, 5)];
        let needed = [String::from("StorageAccounts")];
        let plans = build_plans(&rows, Some(&counted), &prices, &needed);
        let of = |name: &str| plans.iter().find(|p| p["name"] == name).unwrap_or(&Value::Null);

        assert_eq!(plans.len(), 5, "a retired plan is not shown");
        assert_eq!(of("StorageAccounts")["needed"], true);
        assert_eq!(of("StorageAccounts")["unit_usd"], 9.78);
        assert_eq!(of("StorageAccounts")["subscriptions"][0], json!({ "id": "sub-1", "on": false, "units": 3.0, "usd": 29.35, "trial_days": 30 }));
        // The old plan is charged by use, so its cost is not a number of accounts.
        assert_eq!(of("StorageAccounts")["subscriptions"][1], json!({ "id": "sub-2", "on": true, "sub_plan": "PerTransaction", "by_use": true }));
        // No vault exists, and 11 days and some hours of the trial are left.
        assert_eq!((&of("KeyVaults")["subscriptions"][0]["usd"], &of("KeyVaults")["subscriptions"][0]["trial_days"]), (&json!(0.0), &json!(12)));
        assert_eq!(of("Arm")["subscriptions"][0]["usd"], 5.04);
        assert_eq!(of("VirtualMachines")["subscriptions"][0]["usd"], 9.81, "plan 1 has its own price");
        assert_eq!(of("VirtualMachines")["subscriptions"][1]["usd"], 73.0);
        assert_eq!((&of("AI")["unit"], &of("AI")["unit_usd"]), (&json!("million_tokens"), &json!(0.8)));
        assert!(of("AI")["subscriptions"][0].get("usd").is_none());

        // Without a count or a price there is no cost, and above all no zero.
        for plans in [build_plans(&rows, None, &prices, &needed), build_plans(&rows, Some(&counted), &BTreeMap::new(), &needed)] {
            let storage = plans.iter().find(|p| p["name"] == "StorageAccounts").expect("storage");
            assert!(storage["subscriptions"][0].get("usd").is_none());
        }
    }
}
