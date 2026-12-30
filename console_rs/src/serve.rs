// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Serves the Console until it is told to stop, and makes sure that it then really ends.
//!
//! A live screen keeps its event stream open for as long as the tab is open. Waiting for every
//! connection therefore never ended, until the service manager killed the process.

use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::{header, Method};
use axum::middleware::{from_fn_with_state, Next};
use axum::response::Response;
use axum::Router;
use futures_util::StreamExt;
use std::future::{Future, IntoFuture};
use std::time::Duration;
use tokio::net::TcpListener;
use tokio::sync::watch;

/// Time that open requests get to finish. Kubernetes kills a pod 30 seconds after it asked it to stop.
pub const OPEN_REQUEST_GRACE: Duration = Duration::from_secs(20);

/// Answers requests until `stop` ends. Live streams then end at once, because the page connects again
/// by itself. Every other request, such as a save or a chat answer, gets up to `grace` to finish.
///
/// # Errors
/// Returns the error of the listener.
pub async fn serve_until(
    listener: TcpListener,
    app: Router,
    stop: impl Future<Output = ()> + Send + 'static,
    grace: Duration,
) -> std::io::Result<()> {
    let (tell, stopping) = watch::channel(false);
    let app = app.layer(from_fn_with_state(stopping.clone(), end_live_streams));
    let server = axum::serve(listener, app).with_graceful_shutdown(async move {
        stop.await;
        let _ = tell.send(true);
    });
    tokio::select! {
        served = server.into_future() => served,
        () = async {
            stopped(stopping).await;
            tokio::time::sleep(grace).await;
        } => {
            eprintln!("fdai-console-v1 stops with requests still open after {} s", grace.as_secs());
            Ok(())
        }
    }
}

async fn stopped(mut stopping: watch::Receiver<bool>) {
    let _ = stopping.wait_for(|stop| *stop).await;
}

/// Pages read live streams with GET. A chat answer is an event stream too, but it comes from a POST
/// and has an end, so it may finish.
async fn end_live_streams(
    State(stopping): State<watch::Receiver<bool>>,
    request: Request,
    next: Next,
) -> Response {
    let reads = request.method() == Method::GET;
    let response = next.run(request).await;
    let live = reads
        && response
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .is_some_and(|value| value.starts_with("text/event-stream"));
    if !live {
        return response;
    }
    response.map(|body| {
        Body::from_stream(body.into_data_stream().take_until(Box::pin(stopped(stopping))))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::response::sse::{Event, Sse};
    use axum::routing::{get, post};
    use futures_util::stream;
    use std::convert::Infallible;
    use std::time::Instant;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpStream;
    use tokio::sync::oneshot;

    type Served = tokio::task::JoinHandle<std::io::Result<()>>;

    fn first_event() -> impl stream::Stream<Item = Result<Event, Infallible>> {
        stream::once(async { Ok(Event::default().data("first")) })
    }

    /// Starts a server, sends one request to it and waits for the first part of the answer if it has one.
    async fn open(request: &str, grace: Duration, answers: bool) -> (oneshot::Sender<()>, Served, TcpStream) {
        let app = Router::new()
            .route("/live", get(|| async { Sse::new(first_event().chain(stream::pending())) }))
            .route(
                "/answer",
                post(|| async {
                    Sse::new(first_event().chain(stream::once(async {
                        tokio::time::sleep(Duration::from_millis(300)).await;
                        Ok(Event::default().data("last"))
                    })))
                }),
            )
            .route("/stuck", get(std::future::pending::<()>));
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        let (tell, stop) = oneshot::channel();
        let served = tokio::spawn(serve_until(listener, app, async { let _ = stop.await; }, grace));
        let mut client = TcpStream::connect(addr).await.expect("connect");
        client
            .write_all(format!("{request} HTTP/1.1\r\nhost: localhost\r\ncontent-length: 0\r\n\r\n").as_bytes())
            .await
            .expect("send");
        if answers {
            let (mut seen, mut part) = (String::new(), [0_u8; 1024]);
            while !seen.contains("first") {
                let read = client.read(&mut part).await.expect("read");
                assert!(read > 0, "closed early: {seen}");
                seen.push_str(&String::from_utf8_lossy(&part[..read]));
            }
        } else {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        (tell, served, client)
    }

    /// Tells the server to stop. Returns the rest of the answer and the time that the server needed.
    async fn stop(tell: oneshot::Sender<()>, served: Served, mut client: TcpStream) -> (String, Duration) {
        let started = Instant::now();
        tell.send(()).expect("server waits for the stop");
        let mut rest = Vec::new();
        let ended = tokio::time::timeout(Duration::from_secs(10), async {
            if served.await.expect("server task").is_err() {
                panic!("listener error");
            }
            started.elapsed()
        })
        .await
        .expect("the server ends");
        // A connection that was cut has no end that a client can wait for.
        let _ = tokio::time::timeout(Duration::from_millis(300), client.read_to_end(&mut rest)).await;
        (String::from_utf8_lossy(&rest).into_owned(), ended)
    }

    #[tokio::test]
    async fn an_open_live_stream_does_not_hold_up_the_stop() {
        let (tell, served, client) = open("GET /live", Duration::from_secs(8), true).await;
        let (rest, needed) = stop(tell, served, client).await;
        assert!(needed < Duration::from_secs(4), "needed {needed:?}");
        assert!(rest.ends_with("0\r\n\r\n"), "the stream has a proper end: {rest:?}");
    }

    #[tokio::test]
    async fn an_answer_that_is_being_written_may_finish() {
        let (tell, served, client) = open("POST /answer", Duration::from_secs(8), true).await;
        let (rest, needed) = stop(tell, served, client).await;
        assert!(rest.contains("last"), "cut off: {rest:?}");
        assert!(needed < Duration::from_secs(4), "needed {needed:?}");
    }

    #[tokio::test]
    async fn a_request_that_never_ends_is_cut_after_the_grace_time() {
        let grace = Duration::from_millis(400);
        let (tell, served, client) = open("GET /stuck", grace, false).await;
        let (_, needed) = stop(tell, served, client).await;
        assert!(needed >= grace && needed < Duration::from_secs(4), "needed {needed:?}");
    }
}
