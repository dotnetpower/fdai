// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use fdai_http_runtime::base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use fdai_http_runtime::installation_entitlement_transport as codec;
use serde::Deserialize;
use std::io::{self, IsTerminal as _, Read, Write};
use std::path::Path;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RecipientReceipt {
    installation_binding: String,
    deployment_binding: String,
    recipient_fingerprint: String,
    public_key: String,
}

pub fn seal_for_recipient(path: &Path) -> Result<(), &'static str> {
    let file =
        std::fs::File::open(path).map_err(|_| "Could not read the public recipient receipt.")?;
    if !file
        .metadata()
        .is_ok_and(|metadata| metadata.is_file() && metadata.len() <= 2_048)
    {
        return Err("The public recipient receipt must be a bounded regular file.");
    }
    let mut descriptor = Vec::new();
    file.take(2_049)
        .read_to_end(&mut descriptor)
        .map_err(|_| "Could not read the public recipient receipt.")?;
    if descriptor.len() > 2_048 {
        return Err("The public recipient receipt exceeds the size limit.");
    }
    let fields: RecipientReceipt =
        serde_json::from_slice(&descriptor).map_err(|_| "Invalid public recipient receipt.")?;
    let public: [u8; 32] = URL_SAFE_NO_PAD
        .decode(fields.public_key)
        .ok()
        .and_then(|bytes| bytes.try_into().ok())
        .ok_or("Invalid public recipient key.")?;
    let recipient = codec::EntitlementRecipient::new(
        &fields.installation_binding,
        &fields.deployment_binding,
        &fields.recipient_fingerprint,
    )
    .map_err(|_| "Invalid public recipient binding.")?;
    let stdin = io::stdin();
    if stdin.is_terminal() {
        return Err("Supply the original issuer-signed grant on private standard input.");
    }
    let mut token = Vec::new();
    stdin
        .lock()
        .take((codec::MAX_ENTITLEMENT_TOKEN_BYTES + 2) as u64)
        .read_to_end(&mut token)
        .map_err(|_| "Could not read the private issuer-signed grant.")?;
    let trimmed = token.strip_suffix(b"\n").unwrap_or(&token);
    let trimmed = trimmed.strip_suffix(b"\r").unwrap_or(trimmed);
    let envelope = codec::seal_entitlement_token(trimmed, &recipient, &public);
    token.fill(0);
    let envelope =
        envelope.map_err(|_| "Could not seal the verifier-bound installation entitlement.")?;
    io::stdout()
        .lock()
        .write_all(&envelope)
        .map_err(|_| "Could not write the opaque entitlement carrier.")
}
