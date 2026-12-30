// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Asks the model for one chat answer. A busy model (HTTP 429) is asked again only after the time that
//! Azure names, and not at all when that takes longer than an operator would wait.

use super::*;
use fdai_adapter_cloud::{AzureOpenAiConfig, ChatCompletionResult, ChatHistoryMessage, KeylessAzureAdapter};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

/// The longest wait before the answer. After it the console shows the records that it has read.
const ANSWER_PATIENCE: Duration = Duration::from_secs(8);
/// The longest wait before an answer that follows a long look: a weaker model would waste the look.
const LONG_ANSWER_PATIENCE: Duration = Duration::from_secs(30);
/// How long a long answer may stay without its first word. A normal one is complete before that, so the
/// request hangs and a new one is faster.
const SILENCE: Duration = Duration::from_secs(60);
/// The longest wait before the plan. The console gives the whole plan seven seconds.
pub(super) const PLAN_PATIENCE: Duration = Duration::from_secs(2);
/// The wait when Azure refuses without naming a time.
const UNNAMED_WAIT: Duration = Duration::from_secs(2);

/// Why no answer came. The status and code go to the console, which tells the operator.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ModelFailure {
    pub(super) status: u16,
    pub(super) code: &'static str,
    pub(super) message: String,
    /// The time that Azure asked to wait, for a busy model.
    pub(super) wait: Option<Duration>,
}

impl ModelFailure {
    fn read(message: String) -> Self {
        // FDAI's own limit for an hour or a day. Asking again within seconds changes nothing.
        if message.contains("llm_governor_blocked: sliding_") {
            return Self { status: 503, code: "model_budget_reached", message, wait: None };
        }
        let (status, wait) = refusal_of(&message);
        let (status, code) = match status {
            Some(429) => (429, "model_rate_limited"),
            Some(status) if status < 500 && status != 408 => (502, "model_refused"),
            None if message.contains("timed out") => (504, "model_timeout"),
            _ => (502, "azure_openai_upstream_error"),
        };
        let wait = (status == 429).then(|| wait.unwrap_or(UNNAMED_WAIT));
        Self { status, code, message, wait }
    }

    fn busy(deployment: &str, wait: Duration) -> Self {
        Self {
            status: 429,
            code: "model_rate_limited",
            message: format!("deployment {deployment} asked to wait another {} ms", wait.as_millis()),
            wait: Some(wait),
        }
    }

    /// The network does not lead to the model, so waiting or asking again changes nothing.
    pub(super) fn unreachable(message: String) -> Self {
        Self { status: 503, code: "model_unreachable", message, wait: None }
    }

    /// A refused request and a request that already took its whole time would only fail again.
    fn is_worth_another_try(&self) -> bool {
        self.code == "azure_openai_upstream_error"
    }
}

/// The status and the wait in an error text of the adapter: `… HTTP 429 [retry-after-ms=1500]: …`.
fn refusal_of(message: &str) -> (Option<u16>, Option<Duration>) {
    let number_after = |text: &str, mark: &str| {
        let digits = text.split_once(mark)?.1;
        let end = digits.find(|c: char| !c.is_ascii_digit()).unwrap_or(digits.len());
        digits[..end].parse::<u64>().ok()
    };
    // The body of the refusal follows the first colon and can hold any text.
    let head = message.split(": ").next().unwrap_or(message);
    let status = number_after(head, "returned HTTP ").and_then(|s| u16::try_from(s).ok());
    (status, number_after(head, "[retry-after-ms=").map(Duration::from_millis))
}

fn busy_until() -> &'static Mutex<HashMap<String, Instant>> {
    static BUSY: OnceLock<Mutex<HashMap<String, Instant>>> = OnceLock::new();
    BUSY.get_or_init(Mutex::default)
}

/// Every question that uses this deployment waits, not only the one that was refused.
fn remember_busy(deployment: &str, wait: Duration) {
    let until = Instant::now() + wait;
    let mut busy = busy_until().lock().unwrap_or_else(PoisonError::into_inner);
    let entry = busy.entry(deployment.to_string()).or_insert(until);
    *entry = until.max(*entry);
}

fn busy_for(deployment: &str) -> Option<Duration> {
    let mut busy = busy_until().lock().unwrap_or_else(PoisonError::into_inner);
    let now = Instant::now();
    busy.retain(|_, until| *until > now);
    busy.get(deployment).map(|until| until.duration_since(now))
}

/// Waits until the deployment takes requests again. Fails at once when that is not within `patience`.
async fn wait_for_turn(
    deployment: &str,
    patience: Duration,
    notice: Option<&tokio::sync::mpsc::Sender<Event>>,
) -> Result<(), ModelFailure> {
    let Some(wait) = busy_for(deployment) else { return Ok(()) };
    if wait > patience {
        return Err(ModelFailure::busy(deployment, wait));
    }
    if let Some(tx) = notice {
        let data = serde_json::json!({ "wait_ms": u64::try_from(wait.as_millis()).unwrap_or(0) });
        let _ = tx.send(Event::default().event("waiting").data(data.to_string())).await;
    }
    // Waiting questions must not all come back in the same instant.
    let spread = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| u64::from(d.subsec_nanos() % 250));
    tokio::time::sleep(wait + Duration::from_millis(spread)).await;
    Ok(())
}

/// Asks a model with patience, but not one that the network does not reach.
pub(super) async fn with_patience<T, F, R>(
    config: &AzureOpenAiConfig,
    patience: Duration,
    notice: Option<&tokio::sync::mpsc::Sender<Event>>,
    call: F,
) -> Result<T, ModelFailure>
where
    F: FnMut(bool) -> R,
    R: std::future::Future<Output = Result<T, String>>,
{
    model_reach::while_reachable(&config.endpoint, ask_patiently(&config.deployment, patience, notice, call)).await
}

/// Runs `call`, and once more when it failed in a way that can pass. The flag tells the call whether it
/// is a repeat after a broken answer, which is then fetched in one piece.
async fn ask_patiently<T, F, R>(
    deployment: &str,
    patience: Duration,
    notice: Option<&tokio::sync::mpsc::Sender<Event>>,
    mut call: F,
) -> Result<T, ModelFailure>
where
    F: FnMut(bool) -> R,
    R: std::future::Future<Output = Result<T, String>>,
{
    wait_for_turn(deployment, patience, notice).await?;
    let failure = match call(false).await {
        Ok(answer) => return Ok(answer),
        Err(message) => ModelFailure::read(message),
    };
    let in_one_piece = if let Some(wait) = failure.wait {
        remember_busy(deployment, wait);
        wait_for_turn(deployment, patience, notice).await?;
        false
    } else if failure.is_worth_another_try() {
        true
    } else {
        return Err(failure);
    };
    call(in_one_piece).await.map_err(|message| {
        let failure = ModelFailure::read(message);
        if let Some(wait) = failure.wait {
            remember_busy(deployment, wait);
        }
        failure
    })
}

/// Sends each piece of model text to the client as a `delta` event, in order. Await the handle
/// after the sender is dropped, so that later events cannot overtake the text.
fn spawn_delta_forwarder(
    sse_tx: &tokio::sync::mpsc::Sender<Event>,
    wrote: &Arc<AtomicBool>,
) -> (tokio::sync::mpsc::UnboundedSender<String>, tokio::task::JoinHandle<()>) {
    // fdai-ignore: fdai-ql/conc-unbounded-channel-oom reason=holds one model answer, whose length the model call limits
    let (delta_tx, mut delta_rx) = tokio::sync::mpsc::unbounded_channel::<String>();
    let (sse_tx, wrote) = (sse_tx.clone(), wrote.clone());
    let handle = tokio::spawn(async move {
        while let Some(chunk) = delta_rx.recv().await {
            wrote.store(true, Ordering::Relaxed);
            let data = serde_json::json!({ "text": chunk }).to_string();
            if sse_tx.send(Event::default().event("delta").data(data)).await.is_err() {
                break;
            }
        }
    });
    (delta_tx, handle)
}

/// Runs `call`, and starts it anew once when it wrote nothing in `silence`.
async fn anew_when_silent<T, F, R>(silence: Duration, wrote: &AtomicBool, mut call: F) -> T
where
    F: FnMut() -> R,
    R: std::future::Future<Output = T>,
{
    {
        let first = call();
        tokio::pin!(first);
        if let Ok(answer) = tokio::time::timeout(silence, &mut first).await {
            return answer;
        }
        if wrote.load(Ordering::Relaxed) {
            return first.await;
        }
    }
    call().await
}

/// The unchanging part of one chat turn: which model, and what it reads before the question.
pub(super) struct ChatModel<'a> {
    pub(super) adapter: &'a KeylessAzureAdapter,
    pub(super) config: &'a AzureOpenAiConfig,
    pub(super) system: &'a str,
    pub(super) history: &'a [ChatHistoryMessage],
    pub(super) cache_key: &'a str,
    /// The answer judges a look into Azure or holds a plan, so it may take its time.
    pub(super) long: bool,
}

impl ChatModel<'_> {
    /// One answer. With `live` its text goes to the client while it is written.
    pub(super) async fn answer(
        &self,
        question: &str,
        client: &tokio::sync::mpsc::Sender<Event>,
        live: bool,
    ) -> Result<ChatCompletionResult, ModelFailure> {
        let patience = if self.long { LONG_ANSWER_PATIENCE } else { ANSWER_PATIENCE };
        let answer = with_patience(self.config, patience, Some(client), |in_one_piece| async move {
            if in_one_piece {
                return self
                    .adapter
                    .complete_chat_with_history_usage_and_cache_key(
                        self.config, self.system, self.history, question, false, Some(self.cache_key),
                    )
                    .await;
            }
            let wrote = Arc::new(AtomicBool::new(false));
            let stream = || async {
                let (text, sent) = spawn_delta_forwarder(client, &wrote);
                let answer = self
                    .adapter
                    .stream_chat_with_history_usage_and_cache_key(
                        self.config, self.system, self.history, question, Some(self.cache_key), live.then_some(text),
                    )
                    .await;
                let _ = sent.await;
                answer
            };
            // Without live text nobody can tell silence from writing.
            if self.long && live { anew_when_silent(SILENCE, &wrote, stream).await } else { stream().await }
        });
        if self.long {
            // Its time says nothing about the speed of the model.
            return fdai_adapter_cloud::model_routing_policy::untimed(answer).await;
        }
        answer.await
    }
}

#[cfg(test)]
#[path = "patient_model_tests.rs"]
mod tests;
