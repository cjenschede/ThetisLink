// SPDX-License-Identifier: GPL-2.0-or-later
//
//! ThetisLink chat: one text channel and the diagnosis postbox.
//!
//! It runs in a container of its own, so a chat deploy leaves the relay
//! running.
//!
//! What it serves: consent, one shared channel, leaving again, and the
//! diagnosis postbox (`postbox`, `admin_page`).
//!
//! The version handshake here is its own, independent of the ThetisLink wire
//! protocol: the two update separately, so a shared version number would force
//! them to move together again.

mod admin_page;
mod admin_session;
mod guard;
mod postbox;
mod relay_login;
mod http;
mod routes;
mod store;
mod ticket;

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use log::{error, info, warn};
use tokio::io::AsyncWriteExt;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Semaphore;

/// The chat's own protocol version, deliberately not ThetisLink's `VERSION`.
///
/// A client that speaks a higher number than this must fall back rather than
/// break, and so must this server. There is nothing to
/// negotiate yet, but the number ships from the start so a client can ask before
/// there is anything to ask about.
const CHAT_PROTOCOL: u32 = 1;

const PKG_VERSION: &str = env!("CARGO_PKG_VERSION");

/// How long a single request may take from accept to response.
///
/// Requests are small, so this is not about throughput: it is about
/// a connection that opens and then says nothing holding a task forever. The
/// deployment puts the real limits on the container and on Caddy; this is the one the
/// process can enforce by itself.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);

/// Connections served at once. Each may hold up to the largest request (8 MiB) for up
/// to `REQUEST_TIMEOUT`, and nobody has shown a ticket yet when it is accepted; past
/// this many the next connection is closed at once. A handful of stations and
/// clients ask far less than this at the same moment.
const MAX_CONNECTIONS: usize = 32;

#[tokio::main]
async fn main() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();

    let listen = parse_listen(std::env::args().skip(1));
    info!(
        "ThetisLink chat v{} (protocol {}): chat + diagnosis postbox",
        PKG_VERSION, CHAT_PROTOCOL
    );

    let keys = keys_from_env();
    if keys.is_empty() {
        // Refusing to start is the only safe reading: with no key every ticket
        // fails, so the service would answer nothing but 403 while looking
        // healthy. A container that will not start is a problem somebody sees.
        error!("THETISLINK_CHAT_KEYS is not set: refusing to start without it");
        std::process::exit(1);
    }
    info!("{} signing key(s) accepted", keys.len());

    let db = std::env::var("THETISLINK_CHAT_DB").unwrap_or_else(|_| "/data/chat.db".to_string());
    let store = match store::Store::open(&db) {
        Ok(s) => s,
        Err(e) => {
            error!("cannot open {}: {}", db, e);
            std::process::exit(1);
        }
    };
    info!("store at {}", db);

    // The administrator credential, separate from any station ticket: reading
    // other people's reports is a different authority from being in the chat.
    // Absent means the postbox simply has no administrator side, and those paths
    // answer 404 like any other unknown one.
    let admin_token = std::env::var("THETISLINK_CHAT_ADMIN_TOKEN").ok().filter(|t| !t.trim().is_empty());
    if admin_token.is_none() {
        info!("no admin token set: the diagnosis postbox has no administrator side");
    }

    let app = Arc::new(routes::App {
        store: std::sync::Mutex::new(store),
        guard: std::sync::Mutex::new(guard::Guard::default()),
        keys,
        relay_admin: Some(relay_login::relay_admin_addr()),
        sessions: std::sync::Mutex::new(admin_session::Sessions::default()),
        admin_token,
    });

    // Housekeeping on its own clock rather than on the request path: a message
    // must never wait for a prune, and this runs on a machine that is also
    // carrying audio.
    {
        let app = Arc::clone(&app);
        tokio::spawn(async move {
            let mut tick = tokio::time::interval(Duration::from_secs(3600));
            loop {
                tick.tick().await;
                let now = unix_now();
                let Ok(store) = app.store.lock() else {
                    // Said rather than skipped in silence. This is the one
                    // place in the service that swallowed a poisoned lock
                    // without a word, and it is the loop whose whole purpose
                    // is to be visible - the table would simply stop growing
                    // and nobody could find out why.
                    warn!("housekeeping skipped: the store lock is poisoned");
                    continue;
                };
                {
                    let mut ok = true;
                    let messages = match store.prune(now) {
                        Ok((by_age, by_size)) => by_age + by_size,
                        Err(e) => {
                            warn!("pruning failed: {}", e);
                            ok = false;
                            0
                        }
                    };
                    // The postbox has its own expiry and was never on this
                    // timer, so an uncollected report sat there for good - it
                    // is meant to keep a report for thirty days.
                    let postbox = match postbox::prune(&store.conn, now) {
                        Ok(counts) => counts,
                        Err(e) => {
                            warn!("pruning the postbox failed: {}", e);
                            ok = false;
                            postbox::Counts::default()
                        }
                    };
                    // Said every round, including the rounds that remove
                    // nothing. The parts above only speak when they delete
                    // something, and the shortest period here is thirty days -
                    // so on a young service the silence of a working timer and
                    // the silence of a timer that never started read exactly
                    // alike. This is the line that tells them apart.
                    let run = store::Housekeeping {
                        at: now,
                        messages,
                        reports: postbox.reports,
                        replies: postbox.delivered_replies + postbox.undelivered_replies,
                        markers: postbox.markers,
                        ok,
                    };
                    if run.ok {
                        info!(
                            "housekeeping ran: {} message(s), {} report(s), {} answer(s), {} marker(s) removed",
                            run.messages, run.reports, run.replies, run.markers,
                        );
                    } else {
                        warn!("housekeeping ran but did not finish: see the errors above");
                    }
                    // And written down, so this can be watched from the admin
                    // page. Reading it out of a container's log means an ssh
                    // session and remembering the syntax, which is the kind of
                    // check that stops being done.
                    if let Err(e) = store.record_housekeeping(run) {
                        warn!("recording the housekeeping round failed: {}", e);
                    }
                }
            }
        });
    }

    let listener = match TcpListener::bind(listen).await {
        Ok(l) => l,
        Err(e) => {
            error!("cannot bind {}: {}", listen, e);
            std::process::exit(1);
        }
    };
    info!("listening on {}", listen);

    accept_capped(listener, CAP, move |stream, _peer| serve(stream, Arc::clone(&app))).await
}

/// How many connections are served at once, and for how long each. One value for the
/// chat ([`CAP`]); the tests pass a smaller one.
#[derive(Clone, Copy)]
struct Cap {
    max: usize,
    wait: Duration,
}

const CAP: Cap = Cap { max: MAX_CONNECTIONS, wait: REQUEST_TIMEOUT };

/// Accept connections and hand each to `handle`, with at most `cap.max` of them being
/// handled at once and each for at most `cap.wait` (a slow or silent peer must not
/// outlive its usefulness); past `cap.max` a new connection is closed without a byte.
/// Closing is logged at the 1st, 2nd, 4th, 8th ... time: seen if it ever happens, and
/// a flood does not fill the log.
async fn accept_capped<H, F>(listener: TcpListener, cap: Cap, handle: H) -> !
where
    H: Fn(TcpStream, SocketAddr) -> F,
    F: std::future::Future<Output = std::io::Result<()>> + Send + 'static,
{
    let max = cap.max;
    let open = Arc::new(Semaphore::new(max));
    let mut closed: u64 = 0;
    loop {
        match listener.accept().await {
            Ok((stream, peer)) => {
                let Ok(permit) = Arc::clone(&open).try_acquire_owned() else {
                    closed += 1;
                    if closed.is_power_of_two() {
                        warn!("{}: closed, {} connections are being served ({} closed so far)", peer, max, closed);
                    }
                    continue;
                };
                let served = handle(stream, peer);
                let wait = cap.wait;
                tokio::spawn(async move {
                    match tokio::time::timeout(wait, served).await {
                        Ok(Err(e)) => warn!("{}: {}", peer, e),
                        Err(_) => warn!("{}: request timed out", peer),
                        Ok(Ok(())) => {}
                    }
                    drop(permit);
                });
            }
            // An accept error is not a reason to stop listening: one refused
            // connection should not take the service down.
            Err(e) => warn!("accept failed: {}", e),
        }
    }
}

/// `--listen <addr>`, defaulting to the port Caddy proxies `/chat*` to.
fn parse_listen(args: impl Iterator<Item = String>) -> SocketAddr {
    let args: Vec<String> = args.collect();
    let want = args
        .windows(2)
        .find(|w| w[0] == "--listen")
        .map(|w| w[1].clone());
    match want {
        Some(a) => a.parse().unwrap_or_else(|_| {
            warn!("cannot parse --listen {:?}, using the default", a);
            default_listen()
        }),
        None => default_listen(),
    }
}

fn default_listen() -> SocketAddr {
    "0.0.0.0:18082".parse().expect("the default address parses")
}

async fn serve(mut stream: TcpStream, app: Arc<routes::App>) -> std::io::Result<()> {
    let Some(req) = http::read_request(&mut stream).await else {
        // Not a request we can serve. Most of what an open port receives is not.
        stream.write_all(&http::response("400 Bad Request", "{}")).await?;
        return stream.flush().await;
    };
    let now = unix_now();
    let reply = routes::route_async(&app, &req, now).await;
    stream
        .write_all(&http::response_with(
            reply.status,
            reply.content_type,
            &reply.extra_headers,
            &reply.body,
        ))
        .await?;
    stream.flush().await
}

fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// The signing keys the relay uses, from the environment.
///
/// Never from the repository. Comma-separated so two can be live
/// at once during a rotation: the relay switches to the new one while the chat
/// still accepts both, and only then is the old one dropped; no relay restart
/// anywhere in that sequence.
fn keys_from_env() -> Vec<Vec<u8>> {
    match std::env::var("THETISLINK_CHAT_KEYS") {
        Ok(v) => v
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.as_bytes().to_vec())
            .collect(),
        Err(_) => Vec::new(),
    }
}

#[cfg(test)]
mod cap_tests {
    use super::*;
    use tokio::io::AsyncReadExt;

    /// A read that ends within two seconds: the bytes, or none when the other side
    /// closed.
    async fn answer(stream: &mut TcpStream) -> Vec<u8> {
        let mut got = Vec::new();
        let _ = tokio::time::timeout(Duration::from_secs(2), stream.read_to_end(&mut got))
            .await
            .expect("the connection was neither answered nor closed");
        got
    }

    /// A served connection: wait for one byte, then answer "ok" and close.
    async fn echo_ok(mut stream: TcpStream) -> std::io::Result<()> {
        let mut byte = [0u8; 1];
        if stream.read(&mut byte).await? == 1 {
            stream.write_all(b"ok").await?;
        }
        Ok(())
    }

    async fn chat(cap: Cap) -> SocketAddr {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { accept_capped(listener, cap, |stream: TcpStream, _| echo_ok(stream)).await });
        addr
    }

    /// Past `max` connections being served, the next one is closed without a byte;
    /// one that is done gives its place back to the next.
    #[tokio::test]
    async fn past_the_cap_a_connection_is_closed_and_a_finished_one_gives_its_place_back() {
        let addr = chat(Cap { max: 1, wait: Duration::from_secs(5) }).await;

        let mut first = TcpStream::connect(addr).await.unwrap();
        tokio::time::sleep(Duration::from_millis(50)).await;
        let mut second = TcpStream::connect(addr).await.unwrap();
        let _ = second.write_all(b"x").await;
        assert!(answer(&mut second).await.is_empty(), "a second connection was served while the first held the only place");

        first.write_all(b"x").await.unwrap();
        assert_eq!(answer(&mut first).await, b"ok");
        tokio::time::sleep(Duration::from_millis(50)).await;

        let mut third = TcpStream::connect(addr).await.unwrap();
        third.write_all(b"x").await.unwrap();
        assert_eq!(answer(&mut third).await, b"ok", "the place of a finished connection did not come back");
    }

    /// A connection that says nothing holds its place only until `wait`: the clock is
    /// part of the cap, not of what main hands it.
    #[tokio::test]
    async fn a_silent_connection_gives_its_place_back_after_the_wait() {
        let addr = chat(Cap { max: 1, wait: Duration::from_millis(300) }).await;

        let _silent = TcpStream::connect(addr).await.unwrap();
        tokio::time::sleep(Duration::from_millis(50)).await;
        let mut second = TcpStream::connect(addr).await.unwrap();
        let _ = second.write_all(b"x").await;
        assert!(answer(&mut second).await.is_empty(), "served while the silent one held the only place");

        tokio::time::sleep(Duration::from_millis(500)).await;
        let mut third = TcpStream::connect(addr).await.unwrap();
        third.write_all(b"x").await.unwrap();
        assert_eq!(answer(&mut third).await, b"ok", "the silent connection kept its place past the wait");
    }
}
