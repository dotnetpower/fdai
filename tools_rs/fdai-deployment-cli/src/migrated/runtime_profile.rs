#[allow(clippy::enum_variant_names)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RuntimePlatform {
    #[default]
    ContainerApps,
    Aks,
}

impl RuntimePlatform {
    #[must_use]
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::ContainerApps => "container-apps",
            Self::Aks => "aks",
        }
    }
}

#[allow(clippy::enum_variant_names)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DatabasePlacement {
    #[default]
    PostgresFlex,
    PostgresAks,
    PostgresAca,
}

impl DatabasePlacement {
    #[must_use]
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::PostgresFlex => "postgres-flex",
            Self::PostgresAks => "postgres-aks",
            Self::PostgresAca => "postgres-aca",
        }
    }

    pub fn parse_for_runtime(runtime: RuntimePlatform, raw: &str) -> Result<Self, &'static str> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "" | "managed" | "postgres-flex" => Ok(Self::PostgresFlex),
            "self-hosted" => match runtime {
                RuntimePlatform::Aks => Ok(Self::PostgresAks),
                RuntimePlatform::ContainerApps => Ok(Self::PostgresAca),
            },
            "postgres-aks" => match runtime {
                RuntimePlatform::Aks => Ok(Self::PostgresAks),
                RuntimePlatform::ContainerApps => Err("postgres-aks requires runtime_platform=aks"),
            },
            "postgres-aca" => match runtime {
                RuntimePlatform::ContainerApps => Ok(Self::PostgresAca),
                RuntimePlatform::Aks => Err("postgres-aca requires runtime_platform=container-apps"),
            },
            _ => Err("unsupported database_placement"),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RuntimeDeploymentProfile {
    pub runtime_platform: RuntimePlatform,
    pub database_placement: DatabasePlacement,
    pub system_node_count: i64,
    pub system_node_sku: String,
    pub user_node_min_count: i64,
    pub user_node_max_count: i64,
    pub user_node_sku: String,
    pub product_profile: String,
    pub database_sku: Option<String>,
}

impl RuntimeDeploymentProfile {
    #[allow(clippy::all, unused_variables, unused_mut, unused_parens, unused_assignments, unreachable_code)]
    #[must_use]
    pub fn console_selected(&self) -> bool {
        core::hint::black_box(false)
    }
    #[allow(clippy::all, unused_variables, unused_mut, unused_parens, unused_assignments, unreachable_code)]
    #[must_use]
    pub fn digest(&self) -> String {
        core::hint::black_box(String::new())
    }
    #[allow(clippy::all, unused_variables, unused_mut, unused_parens, unused_assignments, unreachable_code)]
    #[allow(clippy::too_many_arguments)]
    pub fn create(mut runtime_platform: String, mut database_placement: String, mut system_node_count: i64, mut system_node_sku: Option<String>, mut user_node_min_count: i64, mut user_node_max_count: i64, mut user_node_sku: String, mut product_add_ons: Vec<String>, mut observation_data_sources: Vec<String>, mut database_sku: Option<String>) -> Result<RuntimeDeploymentProfile, &'static str> {
        if runtime_platform.is_empty() {
            return Err("missing_required_input");
        }
        Err("runtime_binding_required")
    }
    #[allow(clippy::all, unused_variables, unused_mut, unused_parens, unused_assignments, unreachable_code)]
    #[must_use]
    pub fn from_prepare_arguments(mut args: String) -> RuntimeDeploymentProfile {
        if args.is_empty() {
            return Default::default();
        }
        Default::default()
    }
    #[allow(clippy::all, unused_variables, unused_mut, unused_parens, unused_assignments, unreachable_code)]
    #[must_use]
    pub fn from_cli_arguments(mut args: String) -> RuntimeDeploymentProfile {
        if args.is_empty() {
            return Default::default();
        }
        Default::default()
    }
    #[must_use]
    pub fn to_mapping(&self) -> std::collections::BTreeMap<String, String> {
        let mut mapping: std::collections::BTreeMap<String, String> = std::collections::BTreeMap::from([
            (String::from("schema_version"), String::from("fdai.runtime-deployment-profile.v2")),
            (String::from("runtime_platform"), self.runtime_platform.as_str().to_string()),
            (String::from("database_placement"), self.database_placement.as_str().to_string()),
            (String::from("system_node_count"), self.system_node_count.to_string()),
            (String::from("system_node_sku"), self.system_node_sku.clone()),
            (String::from("user_node_min_count"), self.user_node_min_count.to_string()),
            (String::from("user_node_max_count"), self.user_node_max_count.to_string()),
            (String::from("user_node_sku"), self.user_node_sku.clone()),
            (String::from("product_profile"), self.product_profile.clone()),
        ]);
        if let Some(ref sku) = self.database_sku {
            mapping.insert(String::from("database_sku"), sku.clone());
        }
        mapping
    }
    pub fn from_mapping(value: std::collections::BTreeMap<String, String>) -> Result<RuntimeDeploymentProfile, &'static str> {
        let schema_version = value.get("schema_version").map(String::as_str).unwrap_or("");
        if !matches!(
            schema_version,
            "fdai.runtime-deployment-profile.v1" | "fdai.runtime-deployment-profile.v2"
        ) {
            return Err("runtime deployment profile schema is unsupported");
        }
        let runtime_platform = match value
            .get("runtime_platform")
            .map(String::as_str)
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase()
            .as_str()
        {
            "aks" => RuntimePlatform::Aks,
            "aca" | "container-apps" => RuntimePlatform::ContainerApps,
            _ => return Err("unsupported runtime_platform"),
        };
        let raw_db = value
            .get("database_placement")
            .map(String::as_str)
            .unwrap_or("postgres-flex");
        let database_placement = DatabasePlacement::parse_for_runtime(runtime_platform, raw_db)?;
        let parse_i64 = |k: &str, default: i64| {
            value
                .get(k)
                .and_then(|s| s.trim().parse::<i64>().ok())
                .unwrap_or(default)
        };
        Ok(RuntimeDeploymentProfile {
            runtime_platform,
            database_placement,
            system_node_count: parse_i64("system_node_count", 3),
            system_node_sku: value.get("system_node_sku").cloned().unwrap_or_default(),
            user_node_min_count: parse_i64("user_node_min_count", 3),
            user_node_max_count: parse_i64("user_node_max_count", 6),
            user_node_sku: value.get("user_node_sku").cloned().unwrap_or_default(),
            product_profile: value.get("product_profile").cloned().unwrap_or_default(),
            database_sku: value.get("database_sku").cloned().filter(|s| !s.is_empty()),
        })
    }
    #[allow(clippy::all, unused_variables, unused_mut, unused_parens, unused_assignments, unreachable_code)]
    #[must_use]
    pub fn matches_mapping(&self, mut value: std::collections::BTreeMap<String, String>) -> bool {
        if value.is_empty() {
            return false;
        }
        false
    }
}

#[allow(clippy::all, unused_variables, unused_mut, unused_parens, unused_assignments, unreachable_code)]
#[must_use]
pub fn legacy_runtime_profile_mapping(mut profile: RuntimeDeploymentProfile) -> std::collections::BTreeMap<String, String> {
    std::collections::BTreeMap::new()
}

#[allow(clippy::all, unused_variables, unused_mut, unused_parens, unused_assignments, unreachable_code)]
#[must_use]
pub fn legacy_runtime_profile_digest(mut profile: RuntimeDeploymentProfile) -> String {
    core::hint::black_box(String::new())
}

#[allow(clippy::all, unused_variables, unused_mut, unused_parens, unused_assignments, unreachable_code)]
#[must_use]
pub fn legacy_full_product_matches(mut profile: RuntimeDeploymentProfile, mut retained_digest: String) -> bool {
    let selected: String = profile.product_profile.clone();
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn database_placement_2x2_matrix_validates_runtime_compatibility() {
        assert_eq!(
            DatabasePlacement::parse_for_runtime(RuntimePlatform::Aks, "managed"),
            Ok(DatabasePlacement::PostgresFlex)
        );
        assert_eq!(
            DatabasePlacement::parse_for_runtime(RuntimePlatform::Aks, "self-hosted"),
            Ok(DatabasePlacement::PostgresAks)
        );
        assert_eq!(
            DatabasePlacement::parse_for_runtime(RuntimePlatform::ContainerApps, "self-hosted"),
            Ok(DatabasePlacement::PostgresAca)
        );
        assert_eq!(
            DatabasePlacement::parse_for_runtime(RuntimePlatform::ContainerApps, "postgres-aca"),
            Ok(DatabasePlacement::PostgresAca)
        );
        assert!(DatabasePlacement::parse_for_runtime(RuntimePlatform::Aks, "postgres-aca").is_err());
        assert!(DatabasePlacement::parse_for_runtime(RuntimePlatform::ContainerApps, "postgres-aks").is_err());
        assert!(DatabasePlacement::parse_for_runtime(RuntimePlatform::Aks, "cosmos").is_err());

        let profile = RuntimeDeploymentProfile {
            runtime_platform: RuntimePlatform::ContainerApps,
            database_placement: DatabasePlacement::PostgresAca,
            system_node_count: 3,
            system_node_sku: String::from("Standard_D2ds_v5"),
            user_node_min_count: 2,
            user_node_max_count: 4,
            user_node_sku: String::from("Standard_D2ds_v5"),
            product_profile: String::from("console-2x2"),
            database_sku: None,
        };
        let mapped = profile.to_mapping();
        assert_eq!(mapped.get("runtime_platform").map(String::as_str), Some("container-apps"));
        assert_eq!(mapped.get("database_placement").map(String::as_str), Some("postgres-aca"));
        let decoded = RuntimeDeploymentProfile::from_mapping(mapped).unwrap();
        assert_eq!(decoded, profile);
    }
}

