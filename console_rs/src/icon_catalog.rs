// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Icons of Azure types and of products from other companies, read from
//! `assets/js/shell/04a-icon-catalog.js`.
//!
//! The browser runs the same file, so a type or a product is added in one place. A product is only
//! named by a fact from Azure: the resource provider, or the publisher of the image that a virtual
//! machine was made from. A resource name proves nothing and is never read here.

use crate::db::{cell_str, DbHandle};
use fdai_adapter_postgres::pg_quote_literal;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{OnceLock, RwLock};
use std::time::{Duration, Instant};
use tokio::sync::Mutex;

const CATALOG_JS: &str = include_str!("../assets/js/shell/04a-icon-catalog.js");
const MAX_IMAGES: usize = 5_000;

#[derive(Debug, Deserialize)]
pub struct Product {
    pub id: String,
    pub name: String,
    pub kind: String,
    /// Set by `catalog` to the plain picture of the kind when no logo may be shown.
    #[serde(default)]
    pub icon: String,
    #[serde(default)]
    arm: Vec<String>,
    #[serde(default)]
    publishers: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct Kind {
    ko: String,
}

#[derive(Debug, Deserialize)]
struct Catalog {
    kinds: HashMap<String, Kind>,
    products: Vec<Product>,
    azure: HashMap<String, String>,
}

fn catalog() -> &'static Catalog {
    static CATALOG: OnceLock<Catalog> = OnceLock::new();
    CATALOG.get_or_init(|| {
        let object = CATALOG_JS
            .split_once("const ICON_CATALOG = ")
            .and_then(|(_, rest)| rest.trim_end().strip_suffix(';'))
            .unwrap_or_default();
        let mut read: Catalog = serde_json::from_str(object).unwrap_or_else(|_| Catalog {
            kinds: HashMap::new(),
            products: Vec::new(),
            azure: HashMap::new(),
        });
        for icon in read.azure.values_mut() {
            *icon = format!("/azure-icons/{icon}.svg");
        }
        for product in &mut read.products {
            if product.icon.is_empty() {
                product.icon = format!("/vendor-icons/kind-{}.svg", product.kind);
            }
        }
        read
    })
}

/// The type in a resource ID, with the types of nested parts, or the value itself.
fn type_in(value: &str) -> String {
    let low = value.trim().to_ascii_lowercase();
    let Some((_, rest)) = low.rsplit_once("/providers/") else {
        return low;
    };
    let mut parts = rest.split('/');
    let mut found = String::from(parts.next().unwrap_or(""));
    for part in parts.step_by(2).filter(|p| !p.is_empty()) {
        found.push('/');
        found.push_str(part);
    }
    found
}

/// The type of what an ID names: a resource, "resource-group" or "subscription". Empty for any other value.
#[must_use]
pub fn type_of_id(value: &str) -> String {
    let low = value.trim().trim_end_matches('/').to_ascii_lowercase();
    let mut parts = low.rsplit('/');
    let (last, kind, before) = (parts.next().unwrap_or(""), parts.next(), parts.next());
    if low.contains("/providers/") {
        let found = type_in(&low);
        return if found.contains('/') { found } else { String::new() };
    }
    let is_scope = |part: &str| part.strip_prefix("scope-").is_some_and(|hash| hash.len() > 7);
    match kind {
        Some("resourcegroups" | "resource-group" | "resourcegroup" | "resource-groups") => "resource-group".into(),
        Some("subscriptions") if before.is_none_or(|b| b.is_empty() || is_scope(b)) => "subscription".into(),
        None if is_scope(last) => "subscription".into(),
        _ => String::new(),
    }
}

/// The official icon of an Azure type. A part without its own icon has the one of what it belongs to.
#[must_use]
pub fn azure_icon(type_or_id: &str) -> Option<&'static str> {
    let kind = type_in(type_or_id);
    let mut left = kind.as_str();
    loop {
        if let Some(icon) = catalog().azure.get(left) {
            return Some(icon);
        }
        left = left.rsplit_once('/')?.0;
    }
}

/// The product behind a resource provider such as `PaloAltoNetworks.Cloudngfw/firewalls`.
#[must_use]
pub fn product_of_type(type_or_id: &str) -> Option<&'static Product> {
    let kind = type_in(type_or_id);
    let (provider, _) = kind.split_once('/')?;
    catalog().products.iter().find(|p| p.arm.iter().any(|a| a == provider))
}

/// "Palo Alto Networks 방화벽".
#[must_use]
pub fn product_label_ko(product: &Product) -> String {
    match catalog().kinds.get(&product.kind) {
        Some(kind) => format!("{} {}", product.name, kind.ko),
        None => product.name.clone(),
    }
}

type ByRef = HashMap<String, &'static Product>;

fn known_images() -> &'static RwLock<ByRef> {
    static KNOWN: OnceLock<RwLock<ByRef>> = OnceLock::new();
    KNOWN.get_or_init(RwLock::default)
}

/// The product of a resource, by its provider or by the image that `load_image_products` read last.
#[must_use]
pub fn product_of_ref(id: &str) -> Option<&'static Product> {
    product_of_type(id).or_else(|| {
        let known = known_images().read().ok()?;
        known.get(&id.trim().to_ascii_lowercase()).copied()
    })
}

/// The icon of a resource by its ID, or `None` when neither its type nor its product has one here.
#[must_use]
pub fn icon_of_ref(id: &str) -> Option<&'static str> {
    product_of_ref(id).map(|p| p.icon.as_str()).or_else(|| azure_icon(id))
}

fn images_sql() -> String {
    let publishers = catalog()
        .products
        .iter()
        .flat_map(|p| &p.publishers)
        .map(|p| pg_quote_literal(p))
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        // fdai-ignore: fdai.rust.sql-format-string reason=the publishers come from the built-in catalog and are quoted
        "SELECT id, ref, publisher FROM (\
           SELECT id, COALESCE(properties #>> '{{properties,providerRef}}', '') AS ref, \
                  lower(COALESCE(\
                    properties #>> '{{properties,properties,storageProfile,imageReference,publisher}}', \
                    properties #>> '{{properties,properties,virtualMachineProfile,storageProfile,imageReference,publisher}}', \
                    '')) AS publisher \
           FROM ontology_resource \
           WHERE object_type = 'Resource' AND properties->>'type' IN ('compute.vm', 'compute.vm-scale-set')\
         ) machines WHERE publisher IN ({publishers}) ORDER BY id LIMIT {MAX_IMAGES}"
    )
}

/// Reads which virtual machines run the image of a product. A failed read keeps what was known.
pub async fn load_image_products(db: &DbHandle) -> Vec<Value> {
    let Ok(read) = db.query_single_readonly(&images_sql()).await else {
        return Vec::new();
    };
    let mut known = ByRef::new();
    let mut found = Vec::with_capacity(read.rows.len());
    for row in &read.rows {
        let (id, arm_id, publisher) = (cell_str(row, 0), cell_str(row, 1), cell_str(row, 2));
        let Some(product) = catalog().products.iter().find(|p| p.publishers.contains(&publisher)) else {
            continue;
        };
        for key in [&id, &arm_id].into_iter().filter(|k| !k.is_empty()) {
            known.insert(key.to_ascii_lowercase(), product);
        }
        found.push(json!({ "id": id, "ref": arm_id, "product": product.id }));
    }
    if let Ok(mut last) = known_images().write() {
        *last = known;
    }
    found
}

/// Makes `product_of_ref` know the machines of the inventory. Reads them again after a minute at most.
pub async fn refresh_image_products(db: &DbHandle) {
    static LAST: Mutex<Option<Instant>> = Mutex::const_new(None);
    let mut last = LAST.lock().await;
    if last.is_none_or(|at| at.elapsed() > Duration::from_secs(60)) {
        load_image_products(db).await;
        *last = Some(Instant::now());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn every_icon_of_the_catalog_is_a_file() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        assert!(catalog().azure.len() > 100 && catalog().products.len() > 20);
        let icons = catalog().azure.values().chain(catalog().products.iter().map(|p| &p.icon));
        for icon in icons {
            let file = match icon.strip_prefix("/azure-icons/") {
                Some(name) => root.join("../tools/architecture-diagrams/assets/azure").join(name),
                None => root.join("assets").join(icon.trim_start_matches('/')),
            };
            assert!(file.is_file(), "no file for {icon}");
            let (route, name) = icon.trim_start_matches('/').split_once('/').unwrap_or_default();
            assert!(crate::assets::embedded_icon(route, name).is_some(), "the program lacks {icon}");
        }
        assert!(catalog().products.iter().all(|p| catalog().kinds.contains_key(&p.kind)));
    }

    /// `icons.lock.json` says where each picture is from. A changed logo would break the terms of its owner.
    #[test]
    fn vendor_icons_are_the_published_files_and_load_nothing() {
        use fdai_http_runtime::ring::digest::{digest, SHA256};
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/vendor-icons");
        let read = |name: &str| std::fs::read_to_string(dir.join(name)).unwrap_or_default();
        let lock: Value = serde_json::from_str(&read("icons.lock.json")).unwrap_or_default();
        let locked: HashMap<&str, &str> = lock["icons"]
            .as_object()
            .into_iter()
            .flat_map(|icons| icons.values())
            .filter_map(|icon| Some((icon["file"].as_str()?, icon["sha256"].as_str()?)))
            .collect();
        let files: Vec<String> = std::fs::read_dir(&dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|file| file.file_name().to_string_lossy().into_owned())
            .filter(|name| name.ends_with(".svg"))
            .collect();
        assert!(files.len() > locked.len() && !locked.is_empty());
        for name in &files {
            let svg = read(name);
            if !name.starts_with("kind-") {
                let sum = digest(&SHA256, svg.trim_end_matches('\n').as_bytes());
                let hash: String = sum.as_ref().iter().map(|b| format!("{b:02x}")).collect();
                assert_eq!(locked.get(name.as_str()), Some(&hash.as_str()), "{name}");
            }
            let low = svg.to_ascii_lowercase();
            for bad in ["<script", "<foreignobject", "<image", "href=", "url(http", "@import", "onload"] {
                assert!(!low.contains(bad), "{name} holds {bad}");
            }
        }
    }

    #[test]
    fn a_machine_is_a_product_only_by_the_publisher_of_its_image() {
        let sql = images_sql();
        assert!(sql.contains("'paloaltonetworks'") && sql.contains("'fortinet'"));
        assert!(!sql.contains("->>'name'"));
    }

    #[test]
    fn a_product_needs_a_provider_and_not_a_name() {
        let id = "/subscriptions/s/resourceGroups/rg/providers/PaloAltoNetworks.Cloudngfw/firewalls/edge";
        assert_eq!(product_of_ref(id).map(|p| p.id.as_str()), Some("palo-alto"));
        assert_eq!(product_of_type("microsoft.datadog/monitors").map(|p| p.id.as_str()), Some("datadog"));
        for other in [
            "/subscriptions/s/resourceGroups/palo-alto/providers/Microsoft.Compute/virtualMachines/paloaltonetworks",
            "microsoft.network/azurefirewalls",
            "datadog",
            "",
        ] {
            assert!(product_of_ref(other).is_none(), "{other}");
        }
    }

    #[test]
    fn an_id_tells_the_type_and_a_name_does_not() {
        let group = "/subscriptions/s/resourceGroups/rg-aks-sql";
        for (id, kind) in [
            (format!("{group}/providers/Microsoft.Network/virtualNetworks/v/subnets/s"), "microsoft.network/virtualnetworks/subnets"),
            (format!("{group}/providers/Microsoft.Web/sites/kv-app"), "microsoft.web/sites"),
            (group.to_string(), "resource-group"),
            ("scope-0123456789abcdef/resource-group/rg".into(), "resource-group"),
            ("/subscriptions/s/".into(), "subscription"),
            ("scope-0123456789abcdef".into(), "subscription"),
            ("compute.vm".into(), ""),
            ("kv-prod".into(), ""),
            (String::new(), ""),
        ] {
            assert_eq!(type_of_id(&id), kind, "{id}");
        }
    }

    #[test]
    fn a_part_has_the_icon_of_what_it_belongs_to() {
        assert_eq!(azure_icon("microsoft.cdn/profiles/afdendpoints"), Some("/azure-icons/front-door-and-cdn.svg"));
        assert_eq!(
            azure_icon("/subscriptions/s/resourceGroups/rg/providers/Microsoft.Cdn/profiles/p/afdEndpoints/e"),
            Some("/azure-icons/front-door-and-cdn.svg")
        );
        assert_eq!(azure_icon("microsoft.unheard/of"), None);
    }
}
