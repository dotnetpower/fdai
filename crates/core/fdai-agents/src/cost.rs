// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! What a change costs each month, from public list prices.

use crate::change::{azure_type, Change};
use crate::redundancy::Copies;
use crate::waf_gateway::{NETWORK, PRICE_METER};
use serde_json::Value;

const GATEWAY: &str = "Application Gateway";
const POSTGRES: &str = "Azure Database for PostgreSQL";

/// The number of hours that Azure uses for a month.
pub const HOURS_PER_MONTH: f64 = 730.0;

/// The size of one running instance, as the public price list names it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Size {
    service: &'static str,
    region: String,
    sku: String,
    /// Whether the price has the part of the product name that sets it apart.
    named: bool,
}

impl Size {
    /// Reads the size from an inventory row. `None` means that this resource has no hourly price.
    #[must_use]
    pub fn of(resource: &str, location: &str, row: &Value) -> Option<Self> {
        let text = |pointer: &str| row.pointer(pointer).and_then(Value::as_str).unwrap_or("");
        let is_windows = |pointer: &str| text(pointer).eq_ignore_ascii_case("windows");
        let (service, sku, named) = match azure_type(resource).as_str() {
            "microsoft.compute/virtualmachines" => (
                "Virtual Machines",
                text("/properties/hardwareProfile/vmSize").to_string(),
                is_windows("/properties/storageProfile/osDisk/osType"),
            ),
            "microsoft.compute/virtualmachinescalesets" => (
                "Virtual Machines",
                text("/sku/name").to_string(),
                is_windows("/properties/virtualMachineProfile/storageProfile/osDisk/osType"),
            ),
            "microsoft.web/serverfarms" => (
                "Azure App Service",
                // The price list writes `P1 v3` where the resource has `P1v3`.
                text("/sku/name").replacen('v', " v", 1),
                row.pointer("/properties/reserved") == Some(&Value::Bool(true)),
            ),
            // A standby costs as much as the server itself.
            "microsoft.dbforpostgresql/flexibleservers" => (POSTGRES, text("/sku/name").to_string(), false),
            // The price of a gateway that would be deployed into this network.
            NETWORK => (GATEWAY, String::from("Standard"), false),
            _ => return None,
        };
        let region = location.to_ascii_lowercase().replace(' ', "");
        let known = |text: &str| {
            !text.is_empty() && text.chars().all(|c| c.is_ascii_alphanumeric() || " _-".contains(c))
        };
        (known(&region) && known(&sku)).then_some(Self { service, region, sku, named })
    }

    /// One name for each price, for a cache.
    #[must_use]
    pub fn key(&self) -> String {
        format!("{}|{}|{}|{}", self.service, self.region, self.sku, self.named)
    }

    /// The question for the public price list. It names a region and a size, and no customer.
    #[must_use]
    pub fn filter(&self) -> String {
        if self.service == GATEWAY {
            return format!(
                "serviceName eq '{GATEWAY}' and armRegionName eq '{}' and productName eq '{GATEWAY} WAF v2' \
                 and priceType eq 'Consumption'",
                self.region
            );
        }
        let name = if ["Virtual Machines", POSTGRES].contains(&self.service) { "armSkuName" } else { "skuName" };
        format!(
            "serviceName eq '{}' and armRegionName eq '{}' and {name} eq '{}' and priceType eq \
             'Consumption'",
            self.service, self.region, self.sku
        )
    }

    /// The price of one hour in US dollars.
    #[must_use]
    pub fn hourly_price(&self, answer: &Value) -> Option<f64> {
        let part = if self.service == "Virtual Machines" { "Windows" } else { "Linux" };
        answer["Items"].as_array()?.iter().find_map(|item| {
            let text = |field: &str| item[field].as_str().unwrap_or("");
            if self.service == GATEWAY {
                let fits = text("meterName") == PRICE_METER
                    && text("unitOfMeasure") == "1/Hour"
                    && text("currencyCode") == "USD";
                return item["retailPrice"].as_f64().filter(|price| fits && *price >= 0.0);
            }
            let interruptible = ["Spot", "Low Priority"].iter().any(|kind| text("skuName").contains(kind));
            let fits = !interruptible
                && text("unitOfMeasure") == "1 Hour"
                && text("currencyCode") == "USD"
                && text("productName").contains(part) == self.named;
            item["retailPrice"].as_f64().filter(|price| fits && *price >= 0.0)
        })
    }
}

/// The cost of the whole month if it continues as before. The first two days say too little.
#[must_use]
pub fn month_end(spent: f64, days_done: u32, days_in_month: u32) -> Option<f64> {
    (days_done >= 3 && spent.is_finite())
        .then(|| spent / f64::from(days_done) * f64::from(days_in_month.max(days_done)))
}

/// The change of the monthly cost in US dollars, or `None` when nobody can know it.
#[must_use]
pub fn monthly_change(change: &Change, from: &Value, to: &Value, hourly: Option<f64>) -> Option<f64> {
    let instances = match change {
        Change::Tag { .. }
        | Change::PublicNetwork { .. }
        | Change::OpenPort { .. }
        | Change::NetworkRule { .. }
        | Change::RoleGrant { .. }
        | Change::WafRules { .. }
        | Change::Failover
        | Change::Restart { .. }
        | Change::Reboot { .. }
        | Change::Rollout { .. }
        // The nodes cost money, not the copies on them. More nodes are a matter of the cluster.
        | Change::Copies { .. }
        | Change::AppVersion { .. }
        | Change::Task { .. } => return Some(0.0),
        // A container app is billed by its use, so its price for one more replica is not known here.
        // An earlier revision can ask for another size.
        Change::Replicas { .. } | Change::Revision { .. } | Change::AppSize => return None,
        // The snapshot costs for what the disk holds, and nobody knows how much that is. Zones and a second
        // region cost a share that depends on the size and the data.
        Change::SpareDisk | Change::Redundancy(Copies::Zones | Copies::Backups) => return None,
        // Without the storage of the standby.
        Change::Redundancy(Copies::Standby) => {
            let has = |value: &Value| i8::from(value["mode"] != "Disabled");
            f64::from(has(to) - has(from))
        }
        // The workspace charges each gigabyte of logs, and nobody knows the amount before they arrive.
        Change::Diagnostics { .. } => return None,
        // Kept versions and deleted data need storage, and the amount depends on the data.
        Change::Setting { pointer, .. } => {
            let keeps_data = ["Versioning", "etention"].iter().any(|word| pointer.contains(word));
            return (!keeps_data).then_some(0.0);
        }
        // Without traffic. Each unit of traffic costs more.
        Change::WafGateway { .. } => f64::from(i8::from(from["gateway"].is_null()) - i8::from(to["gateway"].is_null())),
        Change::Capacity { .. } => to.as_f64()? - from.as_f64()?,
        Change::Power { on } => {
            let runs = from == "running";
            f64::from(i8::from(*on) - i8::from(runs))
        }
    };
    let amount = if instances == 0.0 { 0.0 } else { instances * hourly? * HOURS_PER_MONTH };
    Some((amount * 100.0).round() / 100.0)
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;
    use crate::change::plan;
    use serde_json::json;

    const VM: &str = "s/resource-group/rg/providers/microsoft.compute/virtualmachines/vm";
    const PLAN: &str = "s/resource-group/rg/providers/microsoft.web/serverfarms/plan";

    fn price(sku: &str, product: &str, hourly: f64) -> Value {
        json!({"skuName": sku, "productName": product, "unitOfMeasure": "1 Hour",
            "currencyCode": "USD", "retailPrice": hourly})
    }

    #[test]
    fn the_price_of_the_same_system_counts_and_a_spot_price_does_not() {
        let row = json!({"properties": {"hardwareProfile": {"vmSize": "Standard_D2s_v5"},
            "storageProfile": {"osDisk": {"osType": "Linux"}}}});
        let size = Size::of(VM, "Korea Central", &row).expect("size");
        assert!(size.filter().contains("armRegionName eq 'koreacentral'"));
        let answer = json!({"Items": [
            price("D2s v5 Spot", "Dsv5 Series", 0.02), price("D2s v5", "Dsv5 Series Windows", 0.21),
            price("D2s v5", "Dsv5 Series", 0.118),
        ]});
        assert_eq!(size.hourly_price(&answer), Some(0.118));
        assert_eq!(size.hourly_price(&Value::Null), None);
        let plan = Size::of(PLAN, "koreacentral", &json!({"sku": {"name": "P1v3"}})).expect("size");
        assert!(plan.filter().contains("skuName eq 'P1 v3'"));
        assert_eq!(Size::of(PLAN, "x' or 1 eq 1", &json!({"sku": {"name": "P1v3"}})), None);
    }

    #[test]
    fn the_month_is_estimated_from_its_finished_days() {
        assert_eq!(month_end(100.0, 10, 30), Some(300.0));
        assert_eq!(month_end(300.0, 30, 30), Some(300.0));
        assert_eq!(month_end(50.0, 2, 30), None);
    }

    #[test]
    fn only_running_instances_change_the_cost() {
        let change = |action: &str, resource: &str, parameters: Value| {
            plan(action, resource, &parameters).expect("valid").expect("known")
        };
        let out = change("ops.scale-out", PLAN, Value::Null);
        assert_eq!(monthly_change(&out, &json!(2), &json!(3), Some(0.1)), Some(73.0));
        assert_eq!(monthly_change(&out, &json!(2), &json!(3), None), None);
        let stop = change("ops.deallocate-vm", VM, Value::Null);
        let cost = monthly_change(&stop, &json!("running"), &json!("deallocated"), Some(0.1));
        assert_eq!(cost, Some(-73.0));
        let tag = change("remediate.tag-add", VM, json!({"tag_name": "a", "tag_value": "b"}));
        assert_eq!(monthly_change(&tag, &Value::Null, &json!("b"), None), Some(0.0));
    }

    #[test]
    fn a_gateway_costs_its_fixed_price_and_the_undo_gives_it_back() {
        let network = "s/resource-group/rg/providers/microsoft.network/virtualnetworks/net";
        let size = Size::of(network, "Korea Central", &Value::Null).expect("size");
        assert!(size.filter().contains("armRegionName eq 'koreacentral' and productName eq 'Application Gateway WAF v2'"));
        let item = |meter: &str, price: f64| json!({"meterName": meter, "unitOfMeasure": "1/Hour", "currencyCode": "USD", "retailPrice": price});
        let answer = json!({"Items": [item("Standard Capacity Units", 0.0144), item("Standard Fixed Cost", 0.5)]});
        assert_eq!(size.hourly_price(&answer), Some(0.5));
        let action = crate::waf_gateway::DEPLOY;
        let change = plan(action, network, &crate::change::example_parameters(action, network)).expect("valid").expect("known");
        let (none, one) = (json!({"gateway": null}), json!({"gateway": {"subnet": "10.0.0.0/24"}}));
        assert_eq!(monthly_change(&change, &none, &one, Some(0.5)), Some(365.0));
        assert_eq!(monthly_change(&change, &one, &none, Some(0.5)), Some(-365.0));
    }
}
