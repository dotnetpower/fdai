//! Single-pass streaming operational & forensic analytics modules for IIS/Web, HTTPERR, and Active Directory.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

pub mod ad_stats;
pub mod beacon_entropy;
pub mod web_stats;
