// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Protects a database against the loss of a zone or of a region.

use serde_json::{json, Value};

/// What the database gets more of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Copies {
    /// A second PostgreSQL server in another zone takes over when the first one fails.
    Standby,
    /// A SQL database runs in several zones.
    Zones,
    /// The backups of a SQL database are also kept in another region.
    Backups,
}

impl Copies {
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Standby => "standby",
            Self::Zones => "zones",
            Self::Backups => "backup-copies",
        }
    }

    #[must_use]
    pub const fn subject(self) -> &'static str {
        match self {
            Self::Standby => "the standby in another zone",
            Self::Zones => "zone redundancy",
            Self::Backups => "the place of the backups",
        }
    }

    /// What the database has now.
    #[must_use]
    pub fn state(self, row: &Value) -> Option<Value> {
        let raw = row["properties"].as_object().map(|_| &row["properties"])?;
        let text = |value: &Value| value.as_str().unwrap_or("").to_ascii_lowercase();
        Some(match self {
            Self::Standby => json!({
                "mode": raw["highAvailability"]["mode"].as_str().unwrap_or("Disabled"),
                "size_fits": !matches!(text(&row["sku"]["tier"]).as_str(), "" | "burstable"),
            }),
            Self::Zones => json!({
                "zones": raw["zoneRedundant"] == true,
                "size_fits": matches!(text(&row["sku"]["tier"]).as_str(), "premium" | "businesscritical" | "generalpurpose"),
                "alone": raw["elasticPoolId"].as_str().unwrap_or("").is_empty(),
            }),
            // Azure takes the request at once and moves the backups within 48 hours. Until then
            // `current` shows the earlier place, and asking again would change nothing.
            Self::Backups => json!({
                "copies": raw["requestedBackupStorageRedundancy"].as_str().or(raw["currentBackupStorageRedundancy"].as_str())?,
                "size_fits": text(&row["sku"]["tier"]) != "hyperscale",
            }),
        })
    }

    /// Whether Azure is done with an earlier request.
    #[must_use]
    pub fn is_settled(self, row: &Value) -> bool {
        let raw = &row["properties"];
        let is = |value: &Value, wanted: &[&str]| value.as_str().is_none_or(|text| wanted.contains(&text));
        match self {
            Self::Standby => {
                is(&raw["state"], &["Ready", "Stopped", "Disabled"])
                    && is(&raw["highAvailability"]["state"], &["Healthy", "NotEnabled"])
            }
            Self::Zones => is(&raw["status"], &["Online", "Paused"]),
            Self::Backups => is(&raw["status"], &["Online", "Paused"]),
        }
    }

    /// # Errors
    /// Returns a stable code when only a new database or another size could have it.
    pub fn goal(self, now: &Value) -> Result<Option<Value>, &'static str> {
        let wanted = match self {
            Self::Standby => match now["mode"].as_str() {
                Some("ZoneRedundant") => return Ok(None),
                // Azure first has to remove that one, and the server has none for a while.
                Some("SameZone") => return Err("the_standby_is_in_the_same_zone"),
                _ => json!({"mode": "ZoneRedundant"}),
            },
            Self::Zones if now["zones"] == true => return Ok(None),
            Self::Zones if now["alone"] != true => return Err("the_elastic_pool_decides"),
            Self::Zones => json!({"zones": true}),
            Self::Backups => match now["copies"].as_str() {
                Some("Geo" | "GeoZone") => return Ok(None),
                Some("Zone") => json!({"copies": "GeoZone"}),
                _ => json!({"copies": "Geo"}),
            },
        };
        if now["size_fits"] != true {
            return Err("the_size_of_the_database_does_not_allow_it");
        }
        Ok(Some(wanted))
    }

    const fn field(self) -> &'static str {
        match self {
            Self::Standby => "mode",
            Self::Zones => "zones",
            Self::Backups => "copies",
        }
    }

    #[must_use]
    pub fn restored(self, before: &Value) -> Value {
        json!({self.field(): before[self.field()]})
    }

    /// What Azure is asked for.
    #[must_use]
    pub fn body(self, value: &Value) -> Value {
        let value = &value[self.field()];
        match self {
            Self::Standby => json!({"properties": {"highAvailability": {"mode": value}}}),
            Self::Zones => json!({"properties": {"zoneRedundant": value}}),
            Self::Backups => json!({"properties": {"requestedBackupStorageRedundancy": value}}),
        }
    }

    #[must_use]
    pub fn in_words(self, value: &Value) -> Value {
        let value = &value[self.field()];
        match (self, value.as_str()) {
            (Self::Standby, Some("ZoneRedundant")) => json!("one in another zone, which costs as much as the server itself"),
            (Self::Standby, Some("SameZone")) => json!("one in the same zone"),
            (Self::Standby, _) => json!("none"),
            (Self::Zones, _) => json!(if *value == true { "on" } else { "off" }),
            (Self::Backups, Some("Geo" | "GeoZone")) => json!("this region and a second one, which Azure sets up within 48 hours"),
            (Self::Backups, _) => json!("this region only"),
        }
    }
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn a_server_gets_a_standby_when_its_size_allows_one() {
        let server = |tier: &str, mode: &str, state: &str| json!({"sku": {"tier": tier},
            "properties": {"state": "Ready", "highAvailability": {"mode": mode, "state": state}}});
        let now = |row: &Value| Copies::Standby.state(row).expect("state");
        let alone = server("GeneralPurpose", "Disabled", "NotEnabled");
        let goal = Copies::Standby.goal(&now(&alone)).expect("goal").expect("a change");
        assert_eq!(Copies::Standby.body(&goal), json!({"properties": {"highAvailability": {"mode": "ZoneRedundant"}}}));
        assert_eq!(Copies::Standby.restored(&now(&alone)), json!({"mode": "Disabled"}));
        assert_eq!(Copies::Standby.goal(&now(&server("Burstable", "Disabled", "NotEnabled"))), Err("the_size_of_the_database_does_not_allow_it"));
        assert_eq!(Copies::Standby.goal(&now(&server("GeneralPurpose", "ZoneRedundant", "Healthy"))), Ok(None));
        assert_eq!(Copies::Standby.goal(&now(&server("GeneralPurpose", "SameZone", "Healthy"))), Err("the_standby_is_in_the_same_zone"));
        assert!(Copies::Standby.is_settled(&alone) && !Copies::Standby.is_settled(&server("GeneralPurpose", "ZoneRedundant", "CreatingStandby")));
    }

    #[test]
    fn a_sql_database_keeps_the_zones_of_its_backups() {
        let database = |tier: &str, copies: &str| json!({"sku": {"tier": tier},
            "properties": {"status": "Online", "currentBackupStorageRedundancy": copies}});
        let goal = |row: &Value| Copies::Backups.goal(&Copies::Backups.state(row).expect("state"));
        assert_eq!(goal(&database("GeneralPurpose", "Local")), Ok(Some(json!({"copies": "Geo"}))));
        assert_eq!(goal(&database("GeneralPurpose", "Zone")), Ok(Some(json!({"copies": "GeoZone"}))));
        assert_eq!(goal(&database("GeneralPurpose", "Geo")), Ok(None));
        let mut moving = database("GeneralPurpose", "Local");
        moving["properties"]["requestedBackupStorageRedundancy"] = json!("Geo");
        assert_eq!(goal(&moving), Ok(None), "Azure already works on it");
        assert!(goal(&database("Hyperscale", "Local")).is_err());
        let zones = |row: &Value| Copies::Zones.goal(&Copies::Zones.state(row).expect("state"));
        assert_eq!(zones(&database("Premium", "Geo")), Ok(Some(json!({"zones": true}))));
        assert!(zones(&database("Basic", "Geo")).is_err());
        let mut pooled = database("Premium", "Geo");
        pooled["properties"]["elasticPoolId"] = json!("pool");
        assert_eq!(zones(&pooled), Err("the_elastic_pool_decides"));
    }
}
