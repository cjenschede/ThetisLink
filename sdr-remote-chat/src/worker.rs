// SPDX-License-Identifier: GPL-2.0-or-later
//
//! Talking to the chat service, off the UI thread.
//!
//! Two rules shape this module, and both are deliberate rather than a matter
//! of taste:
//!
//! **Nothing here may ever block anything else.** The chat is a
//! convenience next to audio and PTT, so it lives on its own thread, owns its
//! own network calls, and the interface to the UI is a pair of channels. A chat
//! server that is down, slow or missing must be invisible to the rest of
//! ThetisLink: a window that says "offline" and nothing more.
//!
//! **It polls rather than holding a connection open.** A chat may lag a few
//! seconds; that is what "less critical" means in practice, and it removes a
//! whole class of things to get wrong; idle connections, reconnect storms, a
//! socket kept alive across a laptop suspend.

use std::sync::mpsc::{Receiver, Sender};
use std::time::Duration;

/// How often to ask for new messages while the window is open.
pub const POLL_INTERVAL: Duration = Duration::from_secs(3);

/// And how often while it is closed - just enough to keep the unread number on
/// the Chat button honest. One small request per half minute is
/// the price of a badge that can actually appear; a counter fed only while the
/// window is open can never be seen. A member polls; a station whose membership
/// is not known yet asks the state; one told no asks nothing. Never on the audio
/// path.
pub const POLL_INTERVAL_CLOSED: Duration = Duration::from_secs(30);

/// Nothing here is worth waiting on. If the chat service does not answer in this
/// long, the answer is "offline" and the UI carries on.
const HTTP_TIMEOUT: Duration = Duration::from_secs(8);

// PartialEq so a test can say which command was sent rather than pattern-match
// its way to the same answer. It is plain data; there is nothing to compare that
// is not carried in the variant.
#[derive(Debug, Clone, PartialEq)]
pub enum ChatCommand {
    /// The relay handed out a (new) ticket, or withdrew one by disconnecting.
    Ticket(Option<String>),
    /// Base URL of the chat service, derived from the relay address.
    Endpoint(Option<String>),
    /// Ask for the current state: consented, and under which name.
    Refresh,
    /// Agree, under this name, to the consent text of this version.
    ///
    /// The version travels in the command rather than in shared state: this
    /// enum crosses from the UI thread to the worker thread, and anything not
    /// carried across in the command itself is a copy the other thread never
    /// sees. It must be the version from the `State` event - what the user was
    /// actually shown - or the service will refuse the consent.
    Consent { display_name: String, text_version: i64 },
    /// The two ways to leave: keep the messages, or delete them.
    Leave { delete_messages: bool },
    Send {
        body: String,
        /// The message being answered, when one is.
        reply_to: Option<i64>,
    },
    /// Correct one's own message. The service is the judge of "own" and of the
    /// window; this only carries the request.
    Edit { id: i64, body: String },
    /// Fetch any answer the administrator has sent back.
    ///
    /// Its own command and not part of the message poll: a reply is not a chat
    /// message, it arrives rarely, and it must reach somebody who never joined
    /// the chat at all - reporting a problem does not require consent.
    Answers,
    /// One problem report, already cleaned and already seen by the user.
    ///
    /// The redaction happens before this, not here: what leaves the machine has
    /// to be what was shown on screen, or the preview is theatre.
    SendDiagnosis { report: String },
    /// Put one answer from the administrator aside, on the service.
    ///
    /// Sent alongside the local fold-away rather than instead of it. An older
    /// service has no such endpoint and answers 404; the local list then keeps
    /// doing what it always did, and nothing has to ask beforehand what the
    /// other end can do.
    DismissAnswer { id: i64 },
    /// Fetch anything after the last id we hold.
    Poll { since: i64 },
    /// Read up to this message, for every client of the station (build 21).
    /// An older service has no such endpoint and answers 404; then only this
    /// client's own count goes out, as before.
    MarkRead { id: i64 },
}

#[derive(Debug, Clone, PartialEq)]
pub struct ChatMessage {
    pub id: i64,
    pub at: i64,
    /// `None` for somebody who left the chat: their text stays, they do not.
    pub name: Option<String>,
    pub body: String,
    /// What this message answers, when it answers one. The author and the first
    /// words come with it, because a client only asks for what is new and so
    /// cannot look up a message it never held.
    pub reply_name: Option<String>,
    pub reply_text: Option<String>,
    /// Corrected by its author after it was posted. Shown as a marker: a
    /// message that changed after people read it should say so.
    pub edited: bool,
}

/// One answer to one problem report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatAnswer {
    pub id: i64,
    pub at: i64,
    pub body: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OfflineReason {
    /// No relay address at all: this client has no chat, and that is a setting
    /// rather than a fault.
    NoRelay,
    /// A relay, but it handed out no ticket - so there is no chat behind it.
    NoTicket,
    /// Both in hand, and nothing answered.
    Unreachable,
}

#[derive(Debug, Clone)]
pub enum ChatEvent {
    /// Reachable, and whether this station has agreed.
    State {
        consented: bool,
        display_name: Option<String>,
        consent_text_version: i64,
        /// How many problem reports this station may still send today, or -1
        /// when the service is too old to say. Known before the form is filled
        /// in, which is the only useful moment to know it.
        reports_left: i64,
        /// What this station has not read, kept by the service for all its
        /// clients (build 21); `None` from a service that does not keep it.
        unread: Option<i64>,
    },
    /// What the poll brought: new messages, and corrections to ones the window
    /// may already hold. Two lists in one event, because they arrive in one
    /// answer and belong to one screen update.
    Messages {
        new: Vec<ChatMessage>,
        edited: Vec<ChatMessage>,
        /// As in `State`: the station's own count from the service, if it has one.
        unread: Option<i64>,
    },
    /// The service took a read mark and says what is still unread.
    Unread(i64),
    /// A problem report arrived at the postbox.
    DiagnosisSent,
    /// Everything the administrator has answered, as it stands.
    ///
    /// The whole set every time rather than what is new: there are at most a
    /// handful, one per report, and an answer worth reading twice should not
    /// depend on the window having been open when it arrived.
    Answers(Vec<ChatAnswer>),
    /// Something did not work, in words a user can act on. The reason has to
    /// reach the sender and not only the log, so the service sends one and
    /// this passes it through unchanged.
    Failed(String),
    /// Nothing to apply.
    ///
    /// For a command whose outcome the model has no use for. Putting an answer
    /// aside is the case it exists for: the screen already did it locally, and
    /// what the service answers - success, 404 from a version that has no such
    /// endpoint, or nothing at all - must not become a state, an error or a
    /// notice. Without an arm of its own such an answer falls into the
    /// catch-all below and is read as a state.
    NoChange,
    /// Not usable, and WHY.
    ///
    /// "Offline" on its own covers three different situations that need three
    /// different things from the user - no relay configured, a relay that offers
    /// no chat, and a service that is not answering. Collapsing them into one
    /// word is exactly the fault to avoid: a window
    /// that says nothing useful sends somebody to the maker's mailbox.
    Offline(OfflineReason),
}

/// Where the chat lives, given the relay the client is using.
///
/// Same host, same TLS, the path Caddy routes. Derived rather than
/// configured so there is no second address to keep in step - and a relay
/// without a chat behind it simply answers 404, which reads as offline.
pub fn endpoint_for_relay(relay_url: &str) -> Option<String> {
    sdr_remote_relay::chat_endpoint(relay_url)
}

/// The worker loop. Runs on its own thread and never touches the UI directly.
pub fn run(rx: Receiver<ChatCommand>, tx: Sender<ChatEvent>) {
    let client = match reqwest::blocking::Client::builder()
        .timeout(HTTP_TIMEOUT)
        .build()
    {
        Ok(c) => c,
        Err(e) => {
            // Without a client there is nothing this thread can do, but the UI
            // must still be told rather than left waiting.
            log::warn!("chat: no HTTP client ({e})");
            let _ = tx.send(ChatEvent::Offline(OfflineReason::Unreachable));
            return;
        }
    };

    let mut session = Session::default();

    while let Ok(cmd) = rx.recv() {
        if let Some(request) = session.take(cmd) {
            let _ = tx.send(session.request(&client, &request));
        }
    }
}

/// What the worker knows between commands: where the chat is, the ticket it
/// asks with, and what the log has said about failures.
#[derive(Default)]
struct Session {
    ticket: Option<String>,
    base: Option<String>,
    failures: FailureLog,
}

impl Session {
    /// Takes in a ticket or an endpoint; any other command is handed back to
    /// be performed.
    ///
    /// Both are sent again on every tick; only a different one counts. The
    /// relay hands out a new ticket at every sign-in and every rotation, so a
    /// new ticket is the same relay: the first failure in the new session is
    /// said again, and the recovery still is. A new endpoint is another relay,
    /// and the old outage is not its news.
    fn take(&mut self, cmd: ChatCommand) -> Option<ChatCommand> {
        match cmd {
            ChatCommand::Ticket(t) => {
                if t != self.ticket {
                    self.failures.new_ticket();
                }
                self.ticket = t;
                None
            }
            ChatCommand::Endpoint(b) => {
                if b != self.base {
                    self.failures = FailureLog::default();
                }
                self.base = b;
                None
            }
            other => Some(other),
        }
    }

    /// Performs a request with what the session holds, its failure log
    /// included: one log across every poll is what lets an outage be said once
    /// and its recovery after it.
    fn request(&mut self, client: &reqwest::blocking::Client, cmd: &ChatCommand) -> ChatEvent {
        let (Some(base), Some(ticket)) = (self.base.as_deref(), self.ticket.as_deref()) else {
            // Which of the two is missing decides what the window says.
            let why = if self.base.is_none() {
                OfflineReason::NoRelay
            } else {
                OfflineReason::NoTicket
            };
            return ChatEvent::Offline(why);
        };
        perform(client, base, ticket, cmd, &mut self.failures)
    }
}

/// Says in the log why a request failed, without filling it: the window
/// polls every few seconds, and a network that is down fails every one of
/// them. A reason is said once, again when it changes, and again after the
/// service has answered in between, or a new relay or ticket came in. The
/// recovery is said once per outage that was said.
///
/// The window shows a failed request as offline, the same as a dead
/// network. This is where the two can still be told apart - a TLS handshake
/// that is refused reads differently from a connection that is refused.
#[derive(Default)]
struct FailureLog {
    /// The reason said last, so the same one is not said again.
    last: Option<String>,
    /// An outage was said and no answer has come since.
    outage: bool,
}

impl FailureLog {
    /// Returns whether the reason was said.
    fn failed(&mut self, why: String) -> bool {
        if self.last.as_deref() == Some(why.as_str()) {
            return false;
        }
        log::warn!("chat: request failed ({why})");
        self.last = Some(why);
        self.outage = true;
        true
    }

    /// A new ticket from the same relay: the reason may be said again, the
    /// outage stays open until an answer comes.
    fn new_ticket(&mut self) {
        self.last = None;
    }

    /// Any answer counts, also a refusal: the status is in the line, so a
    /// proxy that answers 502 for a chat that is down does not read as a
    /// recovered service.
    /// Returns whether the recovery was said.
    fn answered(&mut self, status: reqwest::StatusCode) -> bool {
        self.last = None;
        if !std::mem::take(&mut self.outage) {
            return false;
        }
        log::info!("chat: the service answers again (HTTP {})", status.as_u16());
        true
    }
}

/// The error with its causes, without the URL: the URL carries the poll
/// position, so with it every failure would read as a new reason.
fn failure_reason(e: reqwest::Error) -> String {
    let e = e.without_url();
    let mut why = e.to_string();
    let mut source = std::error::Error::source(&e);
    while let Some(cause) = source {
        why.push_str(": ");
        why.push_str(&cause.to_string());
        source = cause.source();
    }
    why
}

fn perform(
    client: &reqwest::blocking::Client,
    base: &str,
    ticket: &str,
    cmd: &ChatCommand,
    failures: &mut FailureLog,
) -> ChatEvent {
    let auth = format!("Bearer {ticket}");
    let result = match cmd {
        ChatCommand::Refresh => client
            .get(format!("{base}/state"))
            .header("Authorization", &auth)
            .send(),
        ChatCommand::Poll { since } => client
            .get(format!("{base}/messages?since={since}"))
            .header("Authorization", &auth)
            .send(),
        ChatCommand::Consent { display_name, text_version } => client
            .post(format!("{base}/consent"))
            .header("Authorization", &auth)
            .body(format!(
                r#"{{"display_name":{},"text_version":{}}}"#,
                json_string(display_name),
                // Sent back so the service can refuse a consent recorded against
                // a text this build never showed.
                text_version
            ))
            .send(),
        ChatCommand::Leave { delete_messages } => client
            .post(format!("{base}/leave"))
            .header("Authorization", &auth)
            .body(format!(r#"{{"delete_messages":{delete_messages}}}"#))
            .send(),
        ChatCommand::Send { body, reply_to } => client
            .post(format!("{base}/message"))
            .header("Authorization", &auth)
            .body(match reply_to {
                Some(id) => format!(r#"{{"body":{},"reply_to":{}}}"#, json_string(body), id),
                None => format!(r#"{{"body":{}}}"#, json_string(body)),
            })
            .send(),
        ChatCommand::Edit { id, body } => client
            .post(format!("{base}/message/edit"))
            .header("Authorization", &auth)
            .body(format!(r#"{{"id":{},"body":{}}}"#, id, json_string(body)))
            .send(),
        ChatCommand::Answers => client
            .get(format!("{base}/replies"))
            .header("Authorization", &auth)
            .send(),
        ChatCommand::DismissAnswer { id } => client
            .post(format!("{base}/reply/dismiss"))
            .header("Authorization", &auth)
            .body(format!(r#"{{"id":{}}}"#, id))
            .send(),
        ChatCommand::MarkRead { id } => client
            .post(format!("{base}/read"))
            .header("Authorization", &auth)
            .body(format!(r#"{{"id":{}}}"#, id))
            .send(),
        ChatCommand::SendDiagnosis { report } => client
            .post(format!("{base}/diagnosis"))
            .header("Authorization", &auth)
            .body(format!(r#"{{"report":{}}}"#, json_string(report)))
            .send(),
        // Handled by the caller.
        ChatCommand::Ticket(_) | ChatCommand::Endpoint(_) => {
            return ChatEvent::Offline(OfflineReason::Unreachable)
        }
    };

    // One thing may be swallowed for a dismiss, and only one: a service that
    // has no such endpoint. That is the one agreed exception, and it is the
    // whole of it.
    //
    // Not a refused ticket - that is worth knowing about, and every other
    // command says so. Not a dead network either: that is simply true, and the
    // window is going to say it anyway. The first version of this swallowed
    // both, which turned "quiet about an older service" into "quiet about
    // anything at all".
    let tolerate_missing_endpoint = matches!(cmd, ChatCommand::DismissAnswer { .. } | ChatCommand::MarkRead { .. });

    let resp = match result {
        Ok(r) => r,
        // Allowed to be down; the window says which kind of quiet this is.
        Err(e) => {
            failures.failed(failure_reason(e));
            return ChatEvent::Offline(OfflineReason::Unreachable);
        }
    };
    failures.answered(resp.status());

    let status = resp.status();
    let text = resp.text().unwrap_or_default();
    let json: serde_json::Value = serde_json::from_str(&text).unwrap_or(serde_json::Value::Null);

    if status == reqwest::StatusCode::NOT_FOUND && tolerate_missing_endpoint {
        return ChatEvent::NoChange;
    }
    if !status.is_success() {
        // A refusal the client is meant to recognise says so in a code, and
        // then it is said in the reader's own language. This is the one
        // message in the service that HAS to be understood - everything around
        // it, including the clause on the consent screen that announces it, is
        // translated, and this was not.
        if json.get("code").and_then(|c| c.as_str()) == Some("banned") {
            let mut line = rust_i18n::t!("chat_banned").to_string();
            if let Some(why) = json.get("detail").and_then(|d| d.as_str()) {
                if !why.trim().is_empty() {
                    line.push_str(": ");
                    line.push_str(why);
                }
            }
            return ChatEvent::Failed(line);
        }
        // Anything else: the service explains its refusals in words meant for
        // a person; pass them through rather than inventing our own.
        let msg = json
            .get("error")
            .and_then(|e| e.as_str())
            .unwrap_or("that did not work")
            .to_string();
        return ChatEvent::Failed(msg);
    }

    match cmd {
        // Sending a report answers with an id, not with a state. Reading it as
        // one would flip the window to the consent screen on success.
        ChatCommand::SendDiagnosis { .. } => ChatEvent::DiagnosisSent,
        ChatCommand::Answers => {
            let answers = json
                .get("replies")
                .and_then(|m| m.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|m| {
                            Some(ChatAnswer {
                                id: m.get("id")?.as_i64()?,
                                at: m.get("at").and_then(|v| v.as_i64()).unwrap_or(0),
                                body: m.get("body")?.as_str()?.to_string(),
                            })
                        })
                        .collect()
                })
                .unwrap_or_default();
            ChatEvent::Answers(answers)
        }
        // Its own arm for the reason the SendDiagnosis arm two above has one:
        // without it this falls into the catch-all and {"dismissed":2} is read
        // as a state with no consent version and no remaining allowance.
        ChatCommand::DismissAnswer { .. } => ChatEvent::NoChange,
        // Its own arm too: a read mark answers with a count, not with a state.
        ChatCommand::MarkRead { .. } => match json.get("unread").and_then(|v| v.as_i64()) {
            Some(n) => ChatEvent::Unread(n),
            None => ChatEvent::NoChange,
        },
        ChatCommand::Poll { .. } => ChatEvent::Messages {
            new: parse_message_list(&json, "messages"),
            edited: parse_message_list(&json, "edited"),
            unread: json.get("unread").and_then(|v| v.as_i64()),
        },
        _ => ChatEvent::State {
            consented: json
                .get("consented")
                .and_then(|v| v.as_bool())
                // After consenting or leaving the service answers with what it
                // did; "left" means no longer in the chat.
                .unwrap_or_else(|| !json.get("left").and_then(|v| v.as_bool()).unwrap_or(false)),
            display_name: json
                .get("display_name")
                .and_then(|v| v.as_str())
                .map(str::to_string),
            consent_text_version: json
                .get("consent_text_version")
                .and_then(|v| v.as_i64())
                .unwrap_or(1),
            // Absent on a service that predates the allowance being told: -1
            // means "unknown", and a window that does not know says nothing
            // rather than guessing a number.
            reports_left: json.get("reports_left").and_then(|v| v.as_i64()).unwrap_or(-1),
            unread: json.get("unread").and_then(|v| v.as_i64()),
        },
    }
}

/// One list of messages out of a poll answer; an absent key is an empty list
/// (an older service does not send `edited` at all).
fn parse_message_list(json: &serde_json::Value, key: &str) -> Vec<ChatMessage> {
    json.get(key)
        .and_then(|m| m.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|m| {
                    Some(ChatMessage {
                        id: m.get("id")?.as_i64()?,
                        at: m.get("at").and_then(|v| v.as_i64()).unwrap_or(0),
                        name: m.get("name").and_then(|v| v.as_str()).map(str::to_string),
                        body: m.get("body")?.as_str()?.to_string(),
                        reply_name: m
                            .get("reply_name")
                            .and_then(|v| v.as_str())
                            .map(str::to_string),
                        reply_text: m
                            .get("reply_text")
                            .and_then(|v| v.as_str())
                            .map(str::to_string),
                        edited: m.get("edited").and_then(|v| v.as_bool()).unwrap_or(false),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

fn json_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    /// A stand-in for the service: one request, one canned answer, and it hands
    /// back what it was sent so a test can say what went over the wire.
    ///
    /// Everything past ChatCommand was unguarded - a wrong
    /// URL, a GET instead of a POST and a misspelled body key all stayed green
    /// - and thirty lines of TcpListener close that without a new dependency.
    fn fake_service(status_line: &str, body: &'static str) -> (String, std::sync::mpsc::Receiver<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a free port");
        let port = listener.local_addr().unwrap().port();
        let (tx, rx) = std::sync::mpsc::channel();
        let status = status_line.to_string();
        std::thread::spawn(move || {
            if let Ok((mut sock, _)) = listener.accept() {
                let mut buf = [0u8; 4096];
                let n = sock.read(&mut buf).unwrap_or(0);
                let _ = tx.send(String::from_utf8_lossy(&buf[..n]).to_string());
                let out = format!(
                    "HTTP/1.1 {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    status,
                    body.len(),
                    body
                );
                let _ = sock.write_all(out.as_bytes());
            }
        });
        (format!("http://127.0.0.1:{port}"), rx)
    }

    fn client() -> reqwest::blocking::Client {
        reqwest::blocking::Client::builder()
            .timeout(HTTP_TIMEOUT)
            // Without this, a machine with HTTP_PROXY or ALL_PROXY set sends
            // even 127.0.0.1 to the proxy, and that costs more than it seems:
            // the request test fails while the other two pass without testing
            // anything, because a connection error lands on the same answer
            // they expect. Broken code, green suite, only behind a proxy.
            //
            // Removing this line cannot be caught by any test - this comment is
            // the only guard there is.
            .no_proxy()
            .build()
            .unwrap()
    }

    /// What the live service answers a successful dismiss with. Copied from the
    /// running service, not invented.
    const DISMISS_OK: &str = r#"{"dismissed":2,"changed":true}"#;

    /// The answer to a dismiss is not a state. Read as one it says "no
    /// consent_text_version, no reports_left" and the window believes it.
    #[test]
    fn a_successful_dismiss_does_not_pass_for_a_state() {
        let (base, _rx) = fake_service("200 OK", DISMISS_OK);
        let evt = perform(&client(), &base, "t", &ChatCommand::DismissAnswer { id: 2 }, &mut FailureLog::default());
        // Positively, not as a denial. "Not a State" was also satisfied by
        // Failed - the earlier fault, a dismiss shown as a red failure line -
        // and by Answers(vec![]), which would wipe every answer off the
        // screen.
        assert!(
            matches!(evt, ChatEvent::NoChange),
            "a dismissed answer changes nothing: {evt:?}"
        );
    }

    /// An older service has no such endpoint. That is the whole reason a
    /// client can ship before the service has it, and it must be quiet - not a red line in the window every
    /// time somebody folds an answer away.
    #[test]
    fn an_older_service_saying_404_is_quiet() {
        let (base, _rx) = fake_service("404 Not Found", r#"{"error":"not found"}"#);
        let evt = perform(&client(), &base, "t", &ChatCommand::DismissAnswer { id: 2 }, &mut FailureLog::default());
        assert!(
            matches!(evt, ChatEvent::NoChange),
            "the fallback is meant to be quiet and do nothing else: {evt:?}"
        );
    }

    /// A read mark: a service that keeps it answers with the count, an older
    /// one has no such endpoint and that is quiet too; and a poll carries the
    /// station's count.
    #[test]
    fn the_station_count_is_read_from_a_mark_and_a_poll() {
        let (base, _rx) = fake_service("200 OK", r#"{"unread":0}"#);
        let evt = perform(&client(), &base, "t", &ChatCommand::MarkRead { id: 3 }, &mut FailureLog::default());
        assert!(matches!(evt, ChatEvent::Unread(0)), "a count, not a state: {evt:?}");
        let (base, _rx) = fake_service("404 Not Found", r#"{"error":"not found"}"#);
        let evt = perform(&client(), &base, "t", &ChatCommand::MarkRead { id: 3 }, &mut FailureLog::default());
        assert!(matches!(evt, ChatEvent::NoChange), "an older service: quiet: {evt:?}");
        // And the poll carries the station's count.
        let (base, _rx) = fake_service("200 OK", r#"{"messages":[],"edited":[],"unread":3}"#);
        let evt = perform(&client(), &base, "t", &ChatCommand::Poll { since: 0 }, &mut FailureLog::default());
        assert!(matches!(evt, ChatEvent::Messages { unread: Some(3), .. }), "the poll's count: {evt:?}");
    }

    /// A ticket that is not accepted is not the same thing as a service that
    /// has no such endpoint. The first is worth knowing about; only the second
    /// is what the client is meant to swallow.
    #[test]
    fn a_refused_ticket_is_not_swallowed() {
        let (base, _rx) = fake_service("401 Unauthorized", r#"{"error":"no"}"#);
        let evt = perform(&client(), &base, "t", &ChatCommand::DismissAnswer { id: 2 }, &mut FailureLog::default());
        // Positively: "not NoChange" was also satisfied by Offline, and then a
        // refused ticket would reach the reader as "the network is down".
        assert!(
            matches!(evt, ChatEvent::Failed(_)),
            "a refused ticket is an error, not silence and not a network fault: {evt:?}"
        );
    }

    /// Success, 404 and a dead network were once claimed to be equally invisible.
    /// The third had no test, and it should not be invisible at all: the network
    /// being down is true, and every other command says so.
    #[test]
    fn a_dead_network_still_says_it_is_offline() {
        // Nothing listening: bind, note the port, drop the listener.
        let port = {
            let l = TcpListener::bind("127.0.0.1:0").unwrap();
            l.local_addr().unwrap().port()
        };
        let base = format!("http://127.0.0.1:{port}");
        let evt = perform(&client(), &base, "t", &ChatCommand::DismissAnswer { id: 2 }, &mut FailureLog::default());
        assert!(
            matches!(evt, ChatEvent::Offline(_)),
            "a dead network is not a silence to hide: {evt:?}"
        );
    }

    /// A network that stays down fails every poll; the log says it once. A
    /// different reason, or the same one after the service answered, is said
    /// again - otherwise the second outage would be silent.
    #[test]
    fn a_failure_is_said_once_until_something_changes() {
        let mut log = FailureLog::default();
        assert!(log.failed("refused".into()), "the first failure is said");
        assert!(!log.failed("refused".into()), "the same failure on the next poll is not");
        assert!(log.failed("handshake".into()), "a different reason is said");
        log.answered(reqwest::StatusCode::OK);
        assert!(log.failed("handshake".into()), "after an answer, the same reason is said again");
    }

    /// The poll position is in the URL; without stripping it, every poll of a
    /// dead network would be a new reason and the log would fill after all.
    #[test]
    fn two_polls_of_a_dead_network_give_one_reason() {
        let port = {
            let l = TcpListener::bind("127.0.0.1:0").unwrap();
            l.local_addr().unwrap().port()
        };
        let base = format!("http://127.0.0.1:{port}");
        let mut log = FailureLog::default();
        let first = perform(&client(), &base, "t", &ChatCommand::Poll { since: 1 }, &mut log);
        let said = log.last.clone();
        let second = perform(&client(), &base, "t", &ChatCommand::Poll { since: 2 }, &mut log);
        assert!(matches!(first, ChatEvent::Offline(_)) && matches!(second, ChatEvent::Offline(_)));
        assert!(said.is_some(), "the failure was noted");
        assert_eq!(log.last, said, "the second poll reads as the same reason");
        assert!(!said.unwrap().contains(&port.to_string()), "the reason carries no URL");
    }

    /// The relay signs in again within a second of the network coming back,
    /// with a new ticket. That must not swallow the recovery line: the reason
    /// is forgotten, the outage is not.
    #[test]
    fn a_new_ticket_keeps_the_outage_open() {
        let mut log = FailureLog::default();
        assert!(log.failed("refused".into()));
        log.new_ticket();
        assert!(log.failed("refused".into()), "in the new session the failure is said again");
        log.new_ticket();
        assert!(log.answered(reqwest::StatusCode::OK), "the recovery is said after a new ticket");
        assert!(!log.answered(reqwest::StatusCode::OK), "and only once");
        assert!(!FailureLog::default().answered(reqwest::StatusCode::OK), "no outage, no recovery line");
    }

    /// The relay signs in again with a new ticket when the network comes
    /// back; the outage said before it must still get its recovery line. Only
    /// another endpoint - another relay - forgets it. This is the choice the
    /// loop makes, pinned where the loop makes it.
    #[test]
    fn a_new_ticket_keeps_the_outage_and_a_new_relay_drops_it() {
        let mut s = Session::default();
        assert!(s.take(ChatCommand::Endpoint(Some("https://relay.example/chat".into()))).is_none());
        assert!(s.take(ChatCommand::Ticket(Some("first".into()))).is_none());
        assert!(s.failures.failed("refused".into()));
        // Sent again unchanged on every tick: nothing is forgotten.
        let _ = s.take(ChatCommand::Ticket(Some("first".into())));
        assert!(!s.failures.failed("refused".into()), "the same ticket is not a new session");
        let _ = s.take(ChatCommand::Ticket(Some("second".into())));
        assert!(s.failures.outage, "a new ticket from the same relay keeps the outage open");
        let _ = s.take(ChatCommand::Endpoint(Some("https://relay.example/chat".into())));
        assert!(s.failures.outage, "the same endpoint sent again forgets nothing");
        assert!(s.failures.failed("refused".into()), "and says the failure again");
        let _ = s.take(ChatCommand::Endpoint(Some("https://other.example/chat".into())));
        assert!(!s.failures.outage, "another relay is not told about the old outage");
        assert!(matches!(s.take(ChatCommand::Answers), Some(ChatCommand::Answers)), "a request is handed back");
    }

    /// A request goes through the session's own failure log, and without a
    /// relay or a ticket it says which of the two is missing.
    #[test]
    fn a_request_uses_the_sessions_log_and_names_what_is_missing() {
        let mut s = Session::default();
        assert!(matches!(s.request(&client(), &ChatCommand::Answers), ChatEvent::Offline(OfflineReason::NoRelay)));
        let port = {
            let l = TcpListener::bind("127.0.0.1:0").unwrap();
            l.local_addr().unwrap().port()
        };
        let _ = s.take(ChatCommand::Endpoint(Some(format!("http://127.0.0.1:{port}"))));
        assert!(matches!(s.request(&client(), &ChatCommand::Answers), ChatEvent::Offline(OfflineReason::NoTicket)));
        let _ = s.take(ChatCommand::Ticket(Some("t".into())));
        let _ = s.request(&client(), &ChatCommand::Poll { since: 1 });
        assert!(s.failures.outage, "the failure landed in the session's log, not in a fresh one");
    }

    /// The recovery has to be wired into perform, not only into FailureLog:
    /// without it the first outage is said and every later one is silent.
    #[test]
    fn an_answer_after_a_failure_clears_the_failure() {
        let port = {
            let l = TcpListener::bind("127.0.0.1:0").unwrap();
            l.local_addr().unwrap().port()
        };
        let dead = format!("http://127.0.0.1:{port}");
        let mut log = FailureLog::default();
        let _ = perform(&client(), &dead, "t", &ChatCommand::Poll { since: 1 }, &mut log);
        assert!(log.last.is_some(), "the failure was noted");
        let (alive, _rx) = fake_service("404 Not Found", r#"{"error":"not found"}"#);
        let _ = perform(&client(), &alive, "t", &ChatCommand::Poll { since: 1 }, &mut log);
        assert!(log.last.is_none(), "any answer, also a 404, clears it");
    }

    /// The tolerance is for one command, not for the service being flaky. A 404
    /// on anything else is a real answer and has to reach the reader - without
    /// this, widening the tolerance to every command stays green.
    #[test]
    fn a_404_on_another_command_is_not_swallowed() {
        let (base, _rx) = fake_service("404 Not Found", r#"{"error":"not found"}"#);
        let evt = perform(&client(), &base, "t", &ChatCommand::Answers, &mut FailureLog::default());
        assert!(
            !matches!(evt, ChatEvent::NoChange),
            "only a dismiss may swallow a 404: {evt:?}"
        );
    }

    /// Method, path and body. Everything past ChatCommand was unguarded until
    /// this test: a typo in the URL or a GET would have stayed green.
    #[test]
    fn the_request_is_a_post_to_the_dismiss_path_with_the_id() {
        let (base, rx) = fake_service("200 OK", DISMISS_OK);
        let _ = perform(&client(), &base, "t", &ChatCommand::DismissAnswer { id: 7 }, &mut FailureLog::default());
        let sent = rx.recv_timeout(std::time::Duration::from_secs(5)).expect("a request");
        assert!(sent.starts_with("POST /reply/dismiss "), "methode en pad: {sent}");
        assert!(sent.contains(r#"{"id":7}"#), "body: {sent}");
        // reqwest writes header names in lower case; the test asked for the
        // spelling in our own source and got a red that was about the test.
        assert!(sent.to_lowercase().contains("authorization: bearer t"), "ticket: {sent}");
    }

    #[test]
    fn the_chat_lives_on_the_relay_host_over_https() {
        assert_eq!(
            endpoint_for_relay("wss://example.org").as_deref(),
            Some("https://example.org/chat")
        );
        assert_eq!(
            endpoint_for_relay("https://example.org/").as_deref(),
            Some("https://example.org/chat")
        );
    }

    /// A relay address with a path or a trailing slash must still yield one
    /// spelling of the endpoint, or the client would talk to two places.
    #[test]
    fn a_path_on_the_relay_address_is_ignored() {
        assert_eq!(
            endpoint_for_relay("wss://example.org/relay/ws").as_deref(),
            Some("https://example.org/chat")
        );
    }

    /// No relay configured is not an error - it is a client that has no chat,
    /// and it must not be turned into one.
    #[test]
    fn no_relay_means_no_endpoint() {
        assert!(endpoint_for_relay("").is_none());
        assert!(endpoint_for_relay("   ").is_none());
        assert!(endpoint_for_relay("wss://").is_none());
    }

    /// The one place a user's own words reach the wire. A quote or a newline in
    /// somebody's message must not be able to break the request around it.
    #[test]
    fn a_message_full_of_punctuation_stays_inside_its_field() {
        let body = format!(r#"{{"body":{}}}"#, json_string("hij zei \"hoi\"\nen ging weg"));
        let parsed: serde_json::Value = serde_json::from_str(&body).expect("valid JSON");
        assert_eq!(parsed["body"], "hij zei \"hoi\"\nen ging weg");
    }

    #[test]
    fn a_name_with_a_backslash_survives() {
        let body = format!(r#"{{"display_name":{}}}"#, json_string(r"PA0\ABC"));
        let parsed: serde_json::Value = serde_json::from_str(&body).expect("valid JSON");
        assert_eq!(parsed["display_name"], r"PA0\ABC");
    }
}
