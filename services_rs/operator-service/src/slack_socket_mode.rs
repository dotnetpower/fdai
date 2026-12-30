// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Slack Socket Mode WebSocket worker extracted from `slack_bidirectional_gateway`.

use super::{
    post_slack_json, process_slack_event_payload, process_slack_interaction_payload,
    query_fdai_console_chat, SlackBidirectionalState, SlackRuntimeConfig, MAX_SLACK_BODY_BYTES,
    SLACK_API_TIMEOUT, UNMAPPED_CHAT_REPLY,
};
use fdai_http_runtime::axum::{body::Bytes, http::StatusCode};
use fdai_http_runtime::base64::{engine::general_purpose::STANDARD as B64_STD, Engine as _};
use fdai_http_runtime::http_body_util::Full;
use fdai_http_runtime::hyper::{self, Method, Request};
use fdai_http_runtime::hyper_rustls::HttpsConnectorBuilder;
use fdai_http_runtime::hyper_util::client::legacy::Client;
use fdai_http_runtime::hyper_util::rt::{TokioExecutor, TokioIo};
use fdai_http_runtime::ring::rand as ring_rand;
use fdai_http_runtime::serde_json::{self, json, Value};
use fdai_http_runtime::tokio::{
    self,
    io::{AsyncReadExt, AsyncWriteExt},
    time::{timeout, Duration},
};
use std::sync::atomic::Ordering;
use std::sync::Arc;

fn build_ws_client_frame(opcode: u8, payload: &[u8]) -> Vec<u8> {
    let mut mask = [0u8; 4];
    let rng = ring_rand::SystemRandom::new();
    let _ = ring_rand::SecureRandom::fill(&rng, &mut mask);
    let mut frame = Vec::with_capacity(14 + payload.len());
    frame.push(0x80 | (opcode & 0x0F));
    let len = payload.len();
    if len <= 125 {
        frame.push(0x80 | (len as u8));
    } else if len <= 65_535 {
        frame.push(0x80 | 126);
        frame.extend_from_slice(&(len as u16).to_be_bytes());
    } else {
        frame.push(0x80 | 127);
        frame.extend_from_slice(&(len as u64).to_be_bytes());
    }
    frame.extend_from_slice(&mask);
    for (i, &b) in payload.iter().enumerate() {
        frame.push(b ^ mask[i % 4]);
    }
    frame
}

async fn read_ws_frame<S: tokio::io::AsyncRead + Unpin>(
    stream: &mut S,
) -> Result<(u8, Vec<u8>), String> {
    let mut hdr = [0u8; 2];
    stream
        .read_exact(&mut hdr)
        .await
        .map_err(|_| String::from("ws_eof"))?;
    let opcode = hdr[0] & 0x0F;
    let masked = (hdr[1] & 0x80) != 0;
    let len_byte = hdr[1] & 0x7F;
    let payload_len: usize = if len_byte <= 125 {
        usize::from(len_byte)
    } else if len_byte == 126 {
        let mut ext = [0u8; 2];
        stream
            .read_exact(&mut ext)
            .await
            .map_err(|_| String::from("ws_len16_err"))?;
        usize::from(u16::from_be_bytes(ext))
    } else {
        let mut ext = [0u8; 8];
        stream
            .read_exact(&mut ext)
            .await
            .map_err(|_| String::from("ws_len64_err"))?;
        let raw_len = u64::from_be_bytes(ext);
        if raw_len > (MAX_SLACK_BODY_BYTES as u64) {
            return Err(String::from("ws_frame_too_large"));
        }
        usize::try_from(raw_len).map_err(|_| String::from("ws_len_overflow"))?
    };
    if payload_len > MAX_SLACK_BODY_BYTES {
        return Err(String::from("ws_frame_too_large"));
    }
    let mut mask_key = [0u8; 4];
    if masked {
        stream
            .read_exact(&mut mask_key)
            .await
            .map_err(|_| String::from("ws_mask_err"))?;
    }
    let mut data = vec![0u8; payload_len];
    if payload_len > 0 {
        stream
            .read_exact(&mut data)
            .await
            .map_err(|_| String::from("ws_payload_err"))?;
    }
    if masked {
        for (i, b) in data.iter_mut().enumerate() {
            *b ^= mask_key[i % 4];
        }
    }
    Ok((opcode, data))
}

async fn run_socket_mode_session(
    state: &SlackBidirectionalState,
    app_token: &str,
) -> Result<(), String> {
    let open = post_slack_json(app_token, "apps.connections.open", &json!({})).await?;
    if open.get("ok").and_then(Value::as_bool) != Some(true) {
        let err = open
            .get("error")
            .and_then(Value::as_str)
            .unwrap_or("apps_connections_open_failed");
        return Err(err.to_string());
    }
    let wss_url = open
        .get("url")
        .and_then(Value::as_str)
        .ok_or_else(|| String::from("missing_wss_url"))?;
    let https_url = wss_url
        .strip_prefix("wss://")
        .map(|rest| format!("https://{rest}"))
        .ok_or_else(|| String::from("invalid_wss_scheme"))?;

    let mut ws_key_bytes = [0u8; 16];
    let rng = ring_rand::SystemRandom::new();
    let _ = ring_rand::SecureRandom::fill(&rng, &mut ws_key_bytes);
    let ws_key = B64_STD.encode(ws_key_bytes);

    let https = HttpsConnectorBuilder::new()
        .with_webpki_roots()
        .https_only()
        .enable_http1()
        .build();
    let client = Client::builder(TokioExecutor::new()).build::<_, Full<Bytes>>(https);
    let req = Request::builder()
        .method(Method::GET)
        .uri(&https_url)
        .header("connection", "Upgrade")
        .header("upgrade", "websocket")
        .header("sec-websocket-version", "13")
        .header("sec-websocket-key", &ws_key)
        .body(Full::new(Bytes::new()))
        .map_err(|_| String::from("ws_req_build_failed"))?;
    let resp = timeout(SLACK_API_TIMEOUT, client.request(req))
        .await
        .map_err(|_| String::from("ws_connect_timeout"))?
        .map_err(|_| String::from("ws_connect_failed"))?;
    if resp.status() != StatusCode::SWITCHING_PROTOCOLS {
        return Err(format!("ws_unexpected_status_{}", resp.status().as_u16()));
    }
    let upgraded = hyper::upgrade::on(resp)
        .await
        .map_err(|_| String::from("ws_upgrade_failed"))?;
    let mut io = TokioIo::new(upgraded);
    state.socket_mode_connected.store(true, Ordering::Relaxed);

    loop {
        let frame_res = tokio::select! {
            res = read_ws_frame(&mut io) => res,
            () = state.reload_notify.notified() => {
                state.socket_mode_connected.store(false, Ordering::Relaxed);
                return Ok(());
            }
            () = tokio::time::sleep(Duration::from_secs(5)) => {
                let latest = SlackRuntimeConfig::from_env_and_local_files();
                if latest.app_token.as_deref() != Some(app_token)
                    || latest.bot_token != state.config.bot_token
                {
                    state.socket_mode_connected.store(false, Ordering::Relaxed);
                    return Ok(());
                }
                continue;
            }
        };
        let (opcode, payload) = match frame_res {
            Ok(v) => v,
            Err(e) => {
                state.socket_mode_connected.store(false, Ordering::Relaxed);
                return Err(e);
            }
        };
        match opcode {
            0x09 => {
                let pong = build_ws_client_frame(0x0A, &payload);
                if io.write_all(&pong).await.is_err() {
                    state.socket_mode_connected.store(false, Ordering::Relaxed);
                    return Err(String::from("ws_pong_write_failed"));
                }
            }
            0x08 => {
                state.socket_mode_connected.store(false, Ordering::Relaxed);
                return Ok(());
            }
            0x01 => {
                if let Ok(env) = serde_json::from_slice::<Value>(&payload) {
                    if let Some(env_id) = env.get("envelope_id").and_then(Value::as_str) {
                        let ack = json!({ "envelope_id": env_id }).to_string();
                        let frame = build_ws_client_frame(0x01, ack.as_bytes());
                        let _ = io.write_all(&frame).await;
                    }
                    let env_type = env.get("type").and_then(Value::as_str).unwrap_or("");
                    if env_type == "disconnect" {
                        state.socket_mode_connected.store(false, Ordering::Relaxed);
                        return Ok(());
                    }
                    if let Some(inner) = env.get("payload") {
                        if env_type == "events_api" {
                            let _ = process_slack_event_payload(state, inner).await;
                        } else if env_type == "interactive" {
                            let _ = process_slack_interaction_payload(state, inner).await;
                        } else if env_type == "slash_commands" {
                            let ch = inner
                                .get("channel_id")
                                .and_then(Value::as_str)
                                .unwrap_or("");
                            let user_id =
                                inner.get("user_id").and_then(Value::as_str).unwrap_or("");
                            let may_ask = state.may_ask(user_id);
                            let txt = inner.get("text").and_then(Value::as_str).unwrap_or("");
                            if let (Some(bot_tok), false) =
                                (state.config.bot_token.clone(), ch.is_empty())
                            {
                                let chat_url = state.config.console_chat_url.clone();
                                let console_base = state.config.console_public_url.clone();
                                let console_is_local = state.config.console_url_is_local;
                                let ch_owned = ch.to_string();
                                let q_owned = txt.to_string();
                                if !may_ask {
                                    tokio::spawn(async move {
                                        let msg = json!({
                                            "channel": ch_owned,
                                            "text": UNMAPPED_CHAT_REPLY
                                        });
                                        let _ = post_slack_json(&bot_tok, "chat.postMessage", &msg)
                                            .await;
                                    });
                                    continue;
                                }
                                tokio::spawn(async move {
                                    let sess_id = format!("slack-cmd-{ch_owned}");
                                    let raw_reply = query_fdai_console_chat(
                                        &chat_url,
                                        &q_owned,
                                        &ch_owned,
                                        &sess_id,
                                    )
                                    .await;
                                    let reply = crate::slack_channel_formatter::format_slack_reply(
                                        &raw_reply,
                                        &console_base,
                                        console_is_local,
                                    );
                                    let blocks = crate::slack_channel_formatter::build_slack_route_action_blocks(
                                        &reply,
                                        &raw_reply,
                                        &console_base,
                                        console_is_local,
                                    );
                                    let _ = post_slack_json(
                                        &bot_tok,
                                        "chat.postMessage",
                                        &json!({
                                            "channel": ch_owned,
                                            "text": reply,
                                            "blocks": blocks
                                        }),
                                    )
                                    .await;
                                });
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

/// Spawns the Slack Socket Mode inbound worker.
///
/// Even when `FDAI_SLACK_APP_TOKEN` is absent at startup (for example, before an operator pastes
/// the token in Console Settings -> External Integrations), this worker watches
/// `.fdai/local-channel-edge.env` / `.fdai/local-runtime.env` every few seconds and connects
/// automatically as soon as a valid `xapp-...` token is saved.
pub fn spawn_slack_socket_mode_worker(state: SlackBidirectionalState) {
    let Ok(handle) = tokio::runtime::Handle::try_current() else {
        return;
    };
    handle.spawn(async move {
        let mut backoff_secs = 2u64;
        loop {
            let fresh_cfg = SlackRuntimeConfig::from_env_and_local_files();
            let app_token = fresh_cfg
                .app_token
                .clone()
                .or_else(|| state.config.app_token.clone());
            let Some(app_token) = app_token else {
                state.socket_mode_connected.store(false, Ordering::Relaxed);
                tokio::time::sleep(Duration::from_secs(5)).await;
                continue;
            };
            let runtime_state = if fresh_cfg.app_token.is_some()
                || fresh_cfg.bot_token.is_some()
                || fresh_cfg.signing_secret.is_some()
            {
                SlackBidirectionalState {
                    config: Arc::new(fresh_cfg),
                    ledger: state.ledger.clone(),
                    socket_mode_connected: state.socket_mode_connected.clone(),
                    projection_sink: state.projection_sink.clone(),
                    reload_notify: state.reload_notify.clone(),
                    approvals_enabled: state.approvals_enabled,
                }
            } else {
                state.clone()
            };
            match run_socket_mode_session(&runtime_state, &app_token).await {
                Ok(()) => backoff_secs = 2,
                Err(_) => {
                    tokio::time::sleep(Duration::from_secs(backoff_secs)).await;
                    backoff_secs = (backoff_secs * 2).min(30);
                }
            }
        }
    });
}
