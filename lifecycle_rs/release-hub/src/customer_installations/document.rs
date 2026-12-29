//! The customer installation registry of a Release Hub without PostgreSQL. It keeps the records of
//! `customer_installations.sql` in one private document beside the catalog. Every change loads the
//! document, checks it, and saves it only when no other Hub replica saved in between.

use super::{RegistryResult, PAGE_LIMIT};
use crate::hub_blob_store::HubBlobStore;
use crate::hub_state::{format_unix_rfc3339, now_unix_secs, CatalogError};
use crate::private_document::PrivateDocument;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::Path;
use std::time::Duration;
use tokio::sync::Mutex;

const FILE_NAME: &str = "customer-installations.json";
const SERIAL_LIFETIME_SECS: u64 = 24 * 60 * 60;
const MAX_INSTALLATIONS: usize = 5_000;
/// Reported version changes kept for one installation; the oldest ones go first.
const MAX_OBSERVATIONS: usize = 50;
const MAX_CLAIMS_PER_MINUTE: u32 = 60;
/// Requests with an installation credential. Each one reads the document.
const MAX_REQUESTS_PER_MINUTE: u32 = 600;
/// Normally the deadline ends the attempts first.
const MAX_SAVE_ATTEMPTS: u64 = 60;
const DEADLINE: Duration = Duration::from_secs(8);

#[derive(Clone, Default, Deserialize, Serialize)]
struct Installation {
    installation_id: String,
    customer_name: String,
    label: String,
    serial_digest: String,
    serial_suffix: String,
    /// The text of the serial, which only serial issuers can read in the list.
    #[serde(default)]
    serial: Option<String>,
    issued_by: String,
    issued_at: String,
    expires_at: String,
    #[serde(default)]
    enrollment: Option<Enrollment>,
    #[serde(default)]
    revoked_at: Option<String>,
    #[serde(default)]
    revoked_by: Option<String>,
    /// Sorted by the time of the observation.
    #[serde(default)]
    observations: Vec<Observed>,
    #[serde(default)]
    recipient: Option<Recipient>,
    #[serde(default)]
    carrier: Option<Carrier>,
}

#[derive(Clone, Deserialize, Serialize)]
struct Enrollment {
    claimed_at: String,
    credential_digest: String,
    tenant_id: String,
    subscription_id: String,
}

#[derive(Clone, Deserialize, Serialize)]
struct Observed {
    release_version: String,
    image_digest: String,
    observed_at: String,
    received_at: String,
}

#[derive(Clone, Deserialize, Serialize, PartialEq, Eq)]
pub(super) struct Recipient {
    pub installation_binding: String,
    pub deployment_binding: String,
    pub fingerprint: String,
    pub public_key: String,
}

#[derive(Clone, Deserialize, Serialize)]
struct Carrier {
    carrier: String,
    carrier_digest: String,
    staged_by: String,
    staged_at: String,
    #[serde(default)]
    reserved_at: Option<String>,
}

/// One change of the registry, in the order in which the changes were saved.
#[derive(Clone, Deserialize, Serialize)]
struct AuditEvent {
    at: String,
    /// The object id of a person, or `installation` for a request with its credential or serial.
    actor: String,
    action: String,
    installation_id: String,
}

#[derive(Default, Deserialize, Serialize)]
struct Document {
    #[serde(default)]
    installations: BTreeMap<String, Installation>,
    #[serde(default)]
    audit: Vec<AuditEvent>,
}

pub(super) struct NewSerial<'a> {
    pub installation_id: &'a str,
    pub customer_name: &'a str,
    pub label: &'a str,
    pub serial: &'a str,
    pub serial_digest: &'a str,
    pub serial_suffix: &'a str,
}

/// The credential of an installation and the Azure target that it names.
pub(super) struct Target<'a> {
    pub credential_digest: &'a str,
    pub tenant_id: &'a str,
    pub subscription_id: &'a str,
}

struct Shared {
    store: PrivateDocument,
    minute: u64,
    claims: u32,
    requests: u32,
}

pub(crate) struct DocumentRegistry {
    shared: Mutex<Shared>,
}

/// What a change did: the answer, and the audit action when something has to be saved.
type Changed = (Value, Option<&'static str>, String);

const INSTALLATION_ACTOR: &str = "installation";

fn not_authorized(message: &str) -> CatalogError {
    CatalogError::new(403, message)
}

impl Installation {
    fn active(&self) -> bool {
        self.revoked_at.is_none()
    }

    fn holds(&self, credential_digest: &str) -> bool {
        self.enrollment.as_ref().is_some_and(|e| e.credential_digest == credential_digest)
    }

    fn is_target(&self, target: &Target<'_>) -> bool {
        self.active()
            && self.enrollment.as_ref().is_some_and(|e| {
                e.credential_digest == target.credential_digest
                    && e.tenant_id == target.tenant_id
                    && e.subscription_id == target.subscription_id
            })
    }

    fn row(&self) -> Value {
        let enrollment = self.enrollment.as_ref();
        let latest = self.observations.last();
        json!({
            "installation_id": self.installation_id, "customer_name": self.customer_name,
            "label": self.label, "serial": self.serial, "serial_suffix": self.serial_suffix, "issued_at": self.issued_at,
            "expires_at": self.expires_at, "claimed_at": enrollment.map(|e| &e.claimed_at),
            "revoked_at": self.revoked_at, "tenant_id": enrollment.map(|e| &e.tenant_id),
            "subscription_id": enrollment.map(|e| &e.subscription_id),
            "release_version": latest.map(|o| &o.release_version),
            "image_digest": latest.map(|o| &o.image_digest),
            "observed_at": latest.map(|o| &o.observed_at),
            "received_at": latest.map(|o| &o.received_at),
        })
    }

    /// Records a version report and returns when it was received. Reports that repeat the version
    /// before them only move its time, so the history shows version changes.
    fn observe(&mut self, new: Observed) -> Result<(String, bool), CatalogError> {
        let same = |known: &Observed| {
            known.release_version == new.release_version && known.image_digest == new.image_digest
        };
        let place = self.observations.partition_point(|known| known.observed_at < new.observed_at);
        if let Some(next) = self.observations.get(place) {
            if same(next) {
                return Ok((next.received_at.clone(), false));
            }
            if next.observed_at == new.observed_at {
                return Err(CatalogError::new(
                    409,
                    "Observation conflicts with the existing record for that time.",
                ));
            }
        }
        let received_at = new.received_at.clone();
        match place.checked_sub(1).and_then(|before| self.observations.get_mut(before)) {
            Some(before) if same(before) => *before = new,
            _ => self.observations.insert(place, new),
        }
        let excess = self.observations.len().saturating_sub(MAX_OBSERVATIONS);
        self.observations.drain(..excess);
        Ok((received_at, true))
    }
}

impl Document {
    fn by_credential(&mut self, credential_digest: &str) -> Option<&mut Installation> {
        self.installations.values_mut().find(|row| row.active() && row.holds(credential_digest))
    }

    fn target(&mut self, id: &str, target: &Target<'_>) -> RegistryResult<&mut Installation> {
        self.installations.get_mut(id).filter(|row| row.is_target(target)).ok_or_else(|| {
            not_authorized("Installation authorization or target does not match.")
        })
    }

    fn claim(&mut self, serial_digest: &str, target: &Target<'_>, now: &str) -> RegistryResult<Changed> {
        let refused = || CatalogError::new(401, "Installation enrollment was not accepted.");
        let held_by = self
            .installations
            .values()
            .find(|row| row.holds(target.credential_digest))
            .map(|row| row.installation_id.clone());
        let row = self
            .installations
            .values_mut()
            .find(|row| row.serial_digest == serial_digest && row.active())
            .ok_or_else(refused)?;
        let answer = json!({"installation_id": row.installation_id, "enrolled": true});
        if row.enrollment.is_some() {
            // An exact retry is safe; nothing else takes over the binding.
            return if row.is_target(target) {
                Ok((answer, None, String::new()))
            } else {
                Err(refused())
            };
        }
        if row.expires_at.as_str() <= now {
            return Err(refused());
        }
        if held_by.is_some() {
            return Err(CatalogError::new(409, "This installation credential already has a serial."));
        }
        row.enrollment = Some(Enrollment {
            claimed_at: String::from(now),
            credential_digest: String::from(target.credential_digest),
            tenant_id: String::from(target.tenant_id),
            subscription_id: String::from(target.subscription_id),
        });
        Ok((answer, Some("claim"), row.installation_id.clone()))
    }
}

/// One page and one row more, which tells that another page follows.
fn page<T>(rows: impl Iterator<Item = T>, offset: u32) -> impl Iterator<Item = T> {
    rows.skip(usize::try_from(offset).unwrap_or(usize::MAX)).take(PAGE_LIMIT + 1)
}

impl DocumentRegistry {
    pub(crate) fn beside_catalog(
        blob_store: &Result<Option<HubBlobStore>, &'static str>,
        state_path: Option<&Path>,
    ) -> Self {
        let store = PrivateDocument::beside(blob_store, state_path, FILE_NAME);
        Self { shared: Mutex::new(Shared { store, minute: 0, claims: 0, requests: 0 }) }
    }

    async fn bounded<T>(work: impl std::future::Future<Output = RegistryResult<T>>) -> RegistryResult<T> {
        tokio::time::timeout(DEADLINE, work).await.map_err(|_| {
            CatalogError::unavailable("Customer registry request timed out; reconcile before retrying.")
        })?
    }

    async fn read<T>(&self, view: impl FnOnce(Document) -> RegistryResult<T>) -> RegistryResult<T> {
        Self::bounded(async { view(self.shared.lock().await.store.load().await?) }).await
    }

    /// Applies one change. The closure runs again on fresh records when another replica saved first.
    async fn change(
        &self,
        actor: &str,
        apply: impl Fn(&mut Document, &str) -> RegistryResult<Changed>,
    ) -> RegistryResult<Value> {
        Self::bounded(async {
            let mut shared = self.shared.lock().await;
            for attempt in 1..=MAX_SAVE_ATTEMPTS {
                let mut document: Document = shared.store.load().await?;
                let now = format_unix_rfc3339(now_unix_secs());
                let (answer, action, installation_id) = apply(&mut document, &now)?;
                let Some(action) = action else {
                    return Ok(answer);
                };
                let detail = format!("{action} {installation_id} by {actor}");
                // Version reports have their own history.
                if action != "observe" {
                    document.audit.push(AuditEvent {
                        at: now,
                        actor: String::from(actor),
                        action: String::from(action),
                        installation_id,
                    });
                }
                if shared.store.save(&document).await? {
                    fdai_http_runtime::log_structured_hub_event(
                        "release-hub", "info", "customer_installation_changed", "registry", &detail,
                    );
                    return Ok(answer);
                }
                // Replicas that collided must not collide again at the same moment.
                let [spread] = super::random::<1>()?;
                let wait = u64::from(spread) * attempt.min(8) / 8;
                tokio::time::sleep(Duration::from_millis(5 + wait)).await;
            }
            Err(CatalogError::unavailable("The customer registry is busy. Try again later."))
        })
        .await
    }

    /// Bounds the requests that need no account, before they read the document. Each replica counts
    /// for itself, so that a refused request never has to write.
    pub(super) async fn admit(&self, claim: bool) -> RegistryResult<()> {
        let mut shared = self.shared.lock().await;
        let minute = now_unix_secs() / 60;
        if shared.minute != minute {
            (shared.minute, shared.claims, shared.requests) = (minute, 0, 0);
        }
        let (used, limit) = if claim {
            (&mut shared.claims, MAX_CLAIMS_PER_MINUTE)
        } else {
            (&mut shared.requests, MAX_REQUESTS_PER_MINUTE)
        };
        if *used >= limit {
            return Err(CatalogError::new(429, "Installation enrollment is temporarily rate limited."));
        }
        *used += 1;
        Ok(())
    }

    pub(super) async fn issue(&self, new: &NewSerial<'_>, actor: &str) -> RegistryResult<Value> {
        self.change(actor, |document, now| {
            if document.installations.len() >= MAX_INSTALLATIONS {
                return Err(CatalogError::unavailable("The customer registry is full."));
            }
            if document.installations.contains_key(new.installation_id)
                || document.installations.values().any(|row| row.serial_digest == new.serial_digest)
            {
                return Err(CatalogError::conflict("Generate the installation serial again."));
            }
            let expires_at = format_unix_rfc3339(now_unix_secs().saturating_add(SERIAL_LIFETIME_SECS));
            let answer = json!({"expires_at": expires_at});
            document.installations.insert(
                String::from(new.installation_id),
                Installation {
                    installation_id: String::from(new.installation_id),
                    customer_name: String::from(new.customer_name),
                    label: String::from(new.label),
                    serial_digest: String::from(new.serial_digest),
                    serial_suffix: String::from(new.serial_suffix),
                    serial: Some(String::from(new.serial)),
                    issued_by: String::from(actor),
                    issued_at: String::from(now),
                    expires_at,
                    ..Installation::default()
                },
            );
            Ok((answer, Some("issue"), String::from(new.installation_id)))
        })
        .await
    }

    pub(super) async fn list(&self, offset: u32) -> RegistryResult<Value> {
        self.read(|document| {
            let mut rows: Vec<_> = document.installations.values().collect();
            rows.sort_by(|a, b| {
                b.issued_at.cmp(&a.issued_at).then_with(|| a.installation_id.cmp(&b.installation_id))
            });
            Ok(page(rows.into_iter(), offset).map(Installation::row).collect())
        })
        .await
    }

    pub(super) async fn revoke(&self, id: &str, actor: &str) -> RegistryResult<Value> {
        self.change(actor, |document, now| {
            let row = document
                .installations
                .get_mut(id)
                .ok_or_else(|| CatalogError::new(404, "Installation not found."))?;
            if let Some(revoked_at) = &row.revoked_at {
                return Ok((json!({"revoked_at": revoked_at}), None, String::new()));
            }
            row.revoked_at = Some(String::from(now));
            row.revoked_by = Some(String::from(actor));
            Ok((json!({"revoked_at": now}), Some("revoke"), String::from(id)))
        })
        .await
    }

    pub(super) async fn history(&self, id: &str, offset: u32) -> RegistryResult<Value> {
        self.read(|document| {
            let rows = document.installations.get(id).map_or(&[][..], |row| &row.observations);
            Ok(json!(page(rows.iter().rev(), offset).collect::<Vec<_>>()))
        })
        .await
    }

    pub(super) async fn claim(&self, serial_digest: &str, target: &Target<'_>) -> RegistryResult<Value> {
        self.change(INSTALLATION_ACTOR, |document, now| document.claim(serial_digest, target, now)).await
    }

    pub(super) async fn observe(
        &self,
        id: &str,
        target: &Target<'_>,
        version: &str,
        image_digest: &str,
        observed_unix_seconds: u64,
    ) -> RegistryResult<Value> {
        self.change(INSTALLATION_ACTOR, |document, now| {
            let (received_at, changed) = document.target(id, target)?.observe(Observed {
                release_version: String::from(version),
                image_digest: String::from(image_digest),
                observed_at: format_unix_rfc3339(observed_unix_seconds),
                received_at: String::from(now),
            })?;
            Ok((json!({"received_at": received_at}), changed.then_some("observe"), String::from(id)))
        })
        .await
    }

    pub(super) async fn register_recipient(
        &self,
        id: &str,
        target: &Target<'_>,
        recipient: &Recipient,
    ) -> RegistryResult<Value> {
        self.change(INSTALLATION_ACTOR, |document, _| {
            let row = document.target(id, target)?;
            let answer = json!({"recipient_fingerprint": recipient.fingerprint});
            match &row.recipient {
                Some(known) if known == recipient => Ok((answer, None, String::new())),
                Some(_) => Err(CatalogError::new(
                    409,
                    "An original entitlement recipient already binds this installation.",
                )),
                None => {
                    row.recipient = Some(recipient.clone());
                    Ok((answer, Some("register-recipient"), String::from(id)))
                }
            }
        })
        .await
    }

    pub(super) async fn recipient(&self, id: &str) -> RegistryResult<Value> {
        self.read(|document| {
            let found = document.installations.get(id).filter(|row| row.active());
            let (row, recipient) = found
                .and_then(|row| Some((row, row.recipient.as_ref()?)))
                .ok_or_else(|| CatalogError::new(404, "Installation entitlement recipient not found."))?;
            let carrier = row.carrier.as_ref();
            Ok(json!({
                "installation_binding": recipient.installation_binding,
                "deployment_binding": recipient.deployment_binding,
                "recipient_fingerprint": recipient.fingerprint, "public_key": recipient.public_key,
                "staged_carrier_digest": carrier.map(|c| &c.carrier_digest),
                "delivery_reserved": carrier.is_some_and(|c| c.reserved_at.is_some()),
            }))
        })
        .await
    }

    /// `bindings` are the installation, deployment and recipient that the carrier names.
    pub(super) async fn stage(
        &self,
        id: &str,
        actor: &str,
        bindings: (&str, &str, &str),
        (carrier, digest): (&str, &str),
        expected_digest: Option<&str>,
    ) -> RegistryResult<Value> {
        self.change(actor, |document, now| {
            let conflict = || {
                CatalogError::new(
                    409,
                    "The opaque carrier conflicts with the original recipient or existing delivery.",
                )
            };
            let row = document
                .installations
                .get_mut(id)
                .filter(|row| {
                    row.active()
                        && row.recipient.as_ref().is_some_and(|r| {
                            (r.installation_binding.as_str(), r.deployment_binding.as_str(), r.fingerprint.as_str())
                                == bindings
                        })
                })
                .ok_or_else(conflict)?;
            match &row.carrier {
                Some(known) if known.carrier_digest == digest && known.carrier == carrier => {
                    let answer = json!({"carrier_digest": digest, "staged_at": known.staged_at});
                    return Ok((answer, None, String::new()));
                }
                Some(known)
                    if known.reserved_at.is_some()
                        || expected_digest != Some(known.carrier_digest.as_str()) =>
                {
                    return Err(conflict());
                }
                _ => {}
            }
            row.carrier = Some(Carrier {
                carrier: String::from(carrier),
                carrier_digest: String::from(digest),
                staged_by: String::from(actor),
                staged_at: String::from(now),
                reserved_at: None,
            });
            Ok((json!({"carrier_digest": digest, "staged_at": now}), Some("stage-entitlement"), String::from(id)))
        })
        .await
    }

    pub(super) async fn delivery(&self, credential_digest: &str) -> RegistryResult<Value> {
        self.read(|mut document| {
            let row = document
                .by_credential(credential_digest)
                .ok_or_else(|| not_authorized("Installation authorization required."))?;
            Ok(json!({"carrier": row.carrier.as_ref().map(|c| &c.carrier)}))
        })
        .await
    }

    pub(super) async fn installation(&self, credential_digest: &str) -> RegistryResult<Value> {
        self.read(|mut document| {
            let found = document.by_credential(credential_digest);
            let binding = found.and_then(|row| {
                let enrollment = row.enrollment.as_ref()?;
                Some(json!({"installation_id": row.installation_id, "tenant_id": enrollment.tenant_id,
                    "subscription_id": enrollment.subscription_id}))
            });
            Ok(json!({"installation": binding}))
        })
        .await
    }

    pub(super) async fn reserve(&self, credential_digest: &str, carrier_digest: &str) -> RegistryResult<Value> {
        self.change(INSTALLATION_ACTOR, |document, now| {
            let row = document
                .by_credential(credential_digest)
                .ok_or_else(|| not_authorized("Installation authorization required."))?;
            let id = row.installation_id.clone();
            let carrier = row.carrier.as_mut().filter(|c| c.carrier_digest == carrier_digest).ok_or_else(
                || CatalogError::new(409, "The staged entitlement changed before reservation."),
            )?;
            let action = carrier.reserved_at.is_none().then_some("reserve-entitlement");
            carrier.reserved_at.get_or_insert_with(|| String::from(now));
            Ok((json!({"carrier_digest": carrier_digest}), action, id))
        })
        .await
    }
}

#[cfg(test)]
#[path = "document_tests.rs"]
mod tests;
