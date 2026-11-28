// SPDX-License-Identifier: GPL-2.0-or-later
//
//! The chat as state, without a pixel in sight.
//!
//! Everything the three front ends agree about lives here: the worker thread and
//! its two channels, what has arrived, who we are to the service, and when to
//! ask again. The egui window ([`crate::ChatPanel`]) draws this; the Android
//! bridge hands the same fields to Compose. Neither owns a second copy of the
//! rules, which is the whole reason this file exists - a conversation that
//! behaves differently on a phone than on a desktop is two chats, and the
//! second one is the one nobody tests.
//!
//! Nothing here blocks. The worker does the network on its own thread and this
//! only drains what it sends back, so a chat service that is down or slow
//! cannot get between an operator and their PTT.

use std::collections::HashSet;
use std::sync::mpsc::{Receiver, Sender};
use std::time::{Duration, Instant};

use crate::worker::{ChatAnswer, ChatCommand, ChatEvent, ChatMessage, OfflineReason};

/// How long an answer poll waits. One per report and rare; asking with the
/// conversation's own rhythm would be noise.
const ANSWER_INTERVAL: Duration = Duration::from_secs(30);

/// The version of the consent text THIS BUILD carries.
///
/// It lives beside the text itself (`locales/app.yml`) because that is the
/// thing it describes: raise it when the text changes materially, and a
/// service on a newer text will refuse a consent from a build still showing
/// the old one. Kept in step by hand with the service's own constant - two
/// numbers that must match, and the mismatch is exactly what the refusal is
/// for.
pub const CONSENT_TEXT_VERSION: i64 = 3;

/// How long a message stays its author's to correct, as this side sees it.
///
/// The service allows fifteen minutes and is the judge; this stops offering
/// half a minute earlier, because clocks differ a little between machines and a
/// button that works right up to a boundary it cannot see would sometimes open
/// a field the service is about to refuse.
pub const EDIT_WINDOW_SHOWN_SECS: i64 = 15 * 60 - 30;

/// The window's own memory of the conversation. The service decides what is
/// kept; this only refuses to grow without end.
const MAX_HELD: usize = 500;

/// How long a changed relay address has to stand still before the chat takes
/// it. Long enough for a typist between two keys, short enough to go unnoticed.
pub const RELAY_SETTLE: Duration = Duration::from_secs(1);

/// The chat, as state.
pub struct ChatModel {
    tx: Option<Sender<ChatCommand>>,
    rx: Option<Receiver<ChatEvent>>,
    last_poll: Option<Instant>,
    last_answer_poll: Option<Instant>,

    /// `None` until the service has said. Neither screen is shown before then,
    /// because guessing wrong means showing somebody a consent form they
    /// already filled in.
    pub consented: Option<bool>,
    /// The name others see, as the service knows it.
    pub display_name: String,
    /// Which version of the consent text this build shows, from the last state
    /// event. It goes back with the consent itself, so the service can see that
    /// agreement was given to the text that was actually on screen.
    pub consent_text_version: i64,
    pub messages: Vec<ChatMessage>,
    pub last_id: i64,
    pub unread: usize,
    /// The station's own count from the service (build 21), the same on every
    /// client of the station; `None` from a service that does not keep it, and
    /// then `unread` above, this client's own count, is what the button says.
    server_unread: Option<i64>,
    /// The newest message while the chat is open, and since when it has been
    /// on screen: after `READ_AFTER` it counts as read.
    read_clock: Option<(i64, Instant)>,
    /// The newest message this client has marked read.
    marked_upto: i64,
    /// The relay the chat was last reached through: another one is another
    /// service, whose ids and counts are its own.
    relay_seen: String,
    /// The ticket last passed to the worker. A new one (the relay signed in,
    /// rotated, or another relay's arrived) is asked with at once: an ask
    /// before it had nowhere to go, but did set the clock.
    ticket_seen: Option<String>,
    /// A relay address that differs from `relay_seen`, and since when. The
    /// address is a live text field on desktop and server: it is taken only
    /// once it has stood still for `RELAY_SETTLE`, so typing starts no workers
    /// and sends no ticket to half an address.
    relay_pending: Option<(String, Instant)>,
    /// False until the first tick: the address at the start is a setting, not
    /// typing, and is taken at once.
    ticked: bool,
    /// Answers we have already asked a SECOND time, this session.
    ///
    /// Not the first attempt - that one is made by dismiss_answer and marks
    /// nothing, or the retry below could never fire. This is the one repeat we
    /// allow per answer per session.
    ///
    /// Not persisted, on purpose: a restart is exactly when it is worth asking
    /// again, because a lost attempt is what this is for.
    ///
    dismiss_asked: std::collections::HashSet<i64>,
    pub offline: Option<OfflineReason>,
    pub error: Option<String>,
    /// How many problem reports this station may still send today; -1 when the
    /// service has not said. Known before a form is opened, because being told
    /// at the send button is being told after the work.
    pub reports_left: i64,
    /// What the administrator has answered on this station's problem reports.
    ///
    /// The service is the authority and hands back the whole list on every
    /// poll, so anything a reader folds away has to be remembered on this side
    /// or it returns within seconds. That memory lives HERE and not in a front
    /// end: it used to sit in the desktop chat panel, which meant it was gone
    /// on the next start and never existed on the phone at all (two users,
    /// 2026-08-20).
    pub(crate) answers: Vec<ChatAnswer>,
    /// Answers the reader has folded away, by id. Ids rather than a high-water
    /// mark, so putting one aside does not hide an older one that is still
    /// unread - and a new answer always shows.
    answers_seen: HashSet<i64>,
    /// A report reached the postbox and nobody has been told yet.
    ///
    /// Taken rather than read (see [`Self::take_diagnosis_sent`]), because the
    /// only thing that acts on it is the form closing itself, and that must
    /// happen once. This is the flag whose absence let a form stay open after
    /// a successful send: the sender saw nothing happen, pressed send again,
    /// and again, and reached the day's limit that way (2026-08-12).
    diagnosis_sent: bool,
}

/// How long the newest messages have to be on screen before they count as
/// read: more than five seconds.
pub const READ_AFTER: Duration = Duration::from_secs(5);

impl Default for ChatModel {
    fn default() -> Self {
        Self {
            tx: None,
            rx: None,
            last_poll: None,
            last_answer_poll: None,
            consented: None,
            display_name: String::new(),
            // Until the service says otherwise this is what the build shows.
            consent_text_version: 1,
            messages: Vec::new(),
            last_id: 0,
            unread: 0,
            server_unread: None,
            read_clock: None,
            marked_upto: 0,
            relay_seen: String::new(),
            ticket_seen: None,
            relay_pending: None,
            ticked: false,
            dismiss_asked: std::collections::HashSet::new(),
            // Until a relay says otherwise, there is nothing to talk to. Saying
            // which of the three beats one word covering all of them.
            offline: Some(OfflineReason::NoRelay),
            error: None,
            reports_left: -1,
            answers: Vec::new(),
            answers_seen: HashSet::new(),
            diagnosis_sent: false,
        }
    }
}

impl ChatModel {
    /// Start the worker once, keep it told where to reach the chat, and take in
    /// whatever it has sent back.
    ///
    /// Called every frame (desktop) or every UI tick (Android); everything in it
    /// is cheap and idempotent, because the alternative is a lifecycle spread
    /// over half a dozen call sites.
    ///
    /// `open` is the host's own flag for whether its chat screen is showing:
    /// while it is, the conversation is polled briskly; while it is not, once
    /// every half minute, which is what feeds the unread count on whatever
    /// button opens it. A counter that only counts while you are
    /// already watching counts nothing.
    ///
    /// `looked_at` is more than open: the window in focus, the app in front.
    /// Only it reads the messages (`read_while_open`); `open` keeps steering
    /// how briskly the chat is polled, so a window that is open but behind
    /// another one still shows what arrives without reading it for the station.
    pub fn tick(&mut self, relay_url: &str, ticket: Option<&str>, open: bool, looked_at: bool) {
        // Another relay is another chat service: what this one held is not its,
        // nor whether this station is a member there. Here and not in
        // `forget_conversation`: the `!consented` branch must keep what it knows.
        // The worker goes too, so an answer of the old service that is still on
        // its way cannot put the old conversation back; a new one starts below.
        let ticket_changed = ticket.is_some() && ticket != self.ticket_seen.as_deref();
        if self.take_relay(relay_url, Instant::now()) {
            // The address just taken is another service: asked now, not when
            // the interval of the one before it happens to be up.
            self.poll_soon();
            if !self.relay_seen.is_empty() {
                self.forget_conversation();
                self.consented = None;
                self.display_name.clear();
                // A refusal of the old service is not this one's to show.
                self.error = None;
                // Nor its reason for being offline, which the panel shows
                // before anything else.
                self.offline = None;
                // The administrator's answers are that service's too; asked
                // again of the new one at the next open.
                self.answers.clear();
                self.last_answer_poll = None;
                self.tx = None;
                self.rx = None;
            }
            self.relay_seen = relay_url.to_string();
        }
        if ticket != self.ticket_seen.as_deref() {
            if ticket_changed {
                self.poll_soon();
            }
            self.ticket_seen = ticket.map(str::to_string);
        }
        if self.tx.is_none() {
            let (cmd_tx, cmd_rx) = std::sync::mpsc::channel();
            let (evt_tx, evt_rx) = std::sync::mpsc::channel();
            std::thread::Builder::new()
                .name("chat".to_string())
                .spawn(move || crate::worker::run(cmd_rx, evt_tx))
                .ok();
            self.tx = Some(cmd_tx);
            self.rx = Some(evt_rx);
        }

        // Endpoint and ticket are sent every tick rather than tracked for
        // changes: they are two tiny messages on a channel nobody else uses, and
        // a missed change would leave the window mysteriously offline.
        if let Some(tx) = &self.tx {
            // The address taken, not the one being typed.
            let _ = tx.send(ChatCommand::Endpoint(crate::worker::endpoint_for_relay(&self.relay_seen)));
            let _ = tx.send(ChatCommand::Ticket(ticket.map(str::to_string)));
        }

        self.drain();

        // With the chat closed: a member polls, so the count on the button
        // moves; while membership is not known yet (a fresh start, another
        // relay) the state is asked, so the count does not wait for somebody to
        // open a window; told no, nothing to ask about until the screen opens.
        if !open && self.due(crate::worker::POLL_INTERVAL_CLOSED) {
            match self.consented {
                Some(true) => {
                    self.last_poll = Some(Instant::now());
                    self.send_cmd(ChatCommand::Poll { since: self.last_id });
                }
                None => {
                    self.last_poll = Some(Instant::now());
                    self.send_cmd(ChatCommand::Refresh);
                }
                Some(false) => {}
            }
        }
        self.read_while_open(open && looked_at, Instant::now());
        if open {
            let answers_due = self
                .last_answer_poll
                .map(|t| t.elapsed() >= ANSWER_INTERVAL)
                .unwrap_or(true);
            if answers_due {
                self.last_answer_poll = Some(Instant::now());
                self.send_cmd(ChatCommand::Answers);
            }
            if self.due(crate::worker::POLL_INTERVAL) {
                self.last_poll = Some(Instant::now());
                if self.consented == Some(true) {
                    self.send_cmd(ChatCommand::Poll { since: self.last_id });
                } else {
                    self.send_cmd(ChatCommand::Refresh);
                }
            }
        }
    }

    /// Read means looked at: the chat open and its newest message on screen for
    /// `READ_AFTER`. A newer message starts the clock
    /// again. Then the service hears it once, for every client of the station,
    /// and the count goes out here at once.
    fn read_while_open(&mut self, open: bool, now: Instant) {
        if !open || self.consented != Some(true) || self.last_id == 0 {
            self.read_clock = None;
            return;
        }
        match self.read_clock {
            Some((id, since)) if id == self.last_id => {
                if now.saturating_duration_since(since) >= READ_AFTER && self.last_id > self.marked_upto {
                    self.marked_upto = self.last_id;
                    self.unread = 0;
                    if self.server_unread.is_some() {
                        self.server_unread = Some(0);
                    }
                    // The branch the suite cannot see (window focus, the app's
                    // lifecycle): said, so a field log shows a client found
                    // itself looked at, or did not.
                    log::info!("chat: looked at for five seconds, marking read up to {}", self.last_id);
                    self.send_cmd(ChatCommand::MarkRead { id: self.last_id });
                }
            }
            _ => self.read_clock = Some((self.last_id, now)),
        }
    }

    /// What one service held, gone: on leaving, and when the relay changes.
    fn forget_conversation(&mut self) {
        self.messages.clear();
        self.last_id = 0;
        self.unread = 0;
        self.server_unread = None;
        self.marked_upto = 0;
        self.read_clock = None;
    }

    /// How many messages this station has not read: the service's count when
    /// it keeps one, else this client's own.
    pub fn unread_count(&self) -> usize {
        match self.server_unread {
            Some(n) => n.max(0) as usize,
            None => self.unread,
        }
    }

    fn due(&self, every: Duration) -> bool {
        self.last_poll.map(|t| t.elapsed() >= every).unwrap_or(true)
    }

    /// Whether `relay_url` is the relay the chat now talks to: at once on the
    /// first tick (a setting, not typing), otherwise once it has stood still
    /// for `RELAY_SETTLE`, the wait starting again at every change. Not on
    /// another ticket: a ticket rotates while somebody types too. True only on
    /// the tick that takes it.
    fn take_relay(&mut self, relay_url: &str, now: Instant) -> bool {
        let first = !self.ticked;
        self.ticked = true;
        if relay_url == self.relay_seen {
            self.relay_pending = None;
            return false;
        }
        let since = match &self.relay_pending {
            Some((url, at)) if url == relay_url => *at,
            _ => {
                self.relay_pending = Some((relay_url.to_string(), now));
                now
            }
        };
        let taken = first || now.duration_since(since) >= RELAY_SETTLE;
        if taken {
            self.relay_pending = None;
        }
        taken
    }

    /// Ask again at the next tick rather than waiting out the interval - used
    /// after sending, so your own words appear without a pause.
    pub fn poll_soon(&mut self) {
        self.last_poll = None;
    }

    fn send_cmd(&self, cmd: ChatCommand) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(cmd);
        }
    }

    /// Take in everything the worker has sent since the last call.
    ///
    /// `try_recv` in a loop: the UI thread may never block on this.
    pub fn drain(&mut self) {
        let Some(rx) = &self.rx else { return };
        let mut events = Vec::new();
        while let Ok(evt) = rx.try_recv() {
            events.push(evt);
        }
        for evt in events {
            self.apply(evt);
        }
    }

    /// One event, applied. Split out so the rules can be tested without a
    /// worker thread, a network, or a service.
    pub fn apply(&mut self, evt: ChatEvent) {
        // Anything the service answers is proof the last refusal is over.
        //
        // Here rather than in the arms, and that is the whole point: the
        // message used to be cleared only when the operator did something, so
        // a lifted ban left "you have been removed by the administrator" on
        // screen while the chat was already working - and that is the one
        // refusal after which nobody tries again to find out. Putting the
        // clearing in the `State` arm did not fix it either: a member polls
        // for MESSAGES, and only a non-member asks for state, so the arm that
        // was mended is the arm that never runs for the person affected.
        // One place, no list of events to keep in step (2026-08-16).
        // NoChange is in this list because it means "nothing happened". An
        // action without a consequence may not tidy away a message that is
        // standing there for another reason - and folding an answer away is
        // exactly such an action.
        if !matches!(
            evt,
            ChatEvent::Failed(_) | ChatEvent::Offline(_) | ChatEvent::NoChange
        ) {
            self.error = None;
        }
        match evt {
            ChatEvent::State { consented, display_name, consent_text_version, reports_left, unread } => {
                if self.consented.is_none() {
                    if consented {
                        log::info!(
                            "chat: membership known (member), unread {}",
                            unread.map_or("not counted by the service".to_string(), |n| n.to_string())
                        );
                    } else {
                        // A non-member is told no count at all.
                        log::info!("chat: membership known (not a member)");
                    }
                }
                self.offline = None;
                self.reports_left = reports_left;
                self.consented = Some(consented);
                if let Some(n) = display_name {
                    self.display_name = n;
                }
                self.consent_text_version = consent_text_version;
                // The field as it comes: a service that stops sending it (an
                // older one after a roll-back, another relay) leaves the count
                // to this client again.
                self.server_unread = unread;
                if !consented {
                    // Left the chat: drop what was on screen, or the window
                    // would keep showing a conversation you just left.
                    self.forget_conversation();
                }
            }
            ChatEvent::Unread(n) => {
                self.offline = None;
                self.server_unread = Some(n);
            }
            // Nothing to apply, and that is the whole point: putting an answer
            // aside was already done locally, so what came back may not touch
            // the screen. Its own arm rather than a catch-all, so the next
            // event that arrives here has to be thought about too.
            ChatEvent::NoChange => {}
            ChatEvent::Messages { new, edited, unread } => {
                self.offline = None;
                self.server_unread = unread;
                for m in new {
                    self.last_id = self.last_id.max(m.id);
                    // Your own messages are not unread news to you.
                    if !self.is_mine(&m) {
                        self.unread = self.unread.saturating_add(1);
                    }
                    self.messages.push(m);
                }
                // Corrections land in place: same id, final text, marker on.
                // Not unread - the author fixed a word, nobody said anything
                // new - and not appended, or the fix would arrive as a second
                // copy below the original.
                for e in edited {
                    if let Some(held) = self.messages.iter_mut().find(|m| m.id == e.id) {
                        *held = e;
                    }
                }
                if self.messages.len() > MAX_HELD {
                    let drop = self.messages.len() - MAX_HELD;
                    self.messages.drain(0..drop);
                }
                // The service still counts what this client marked, after the
                // new ones are in: that mark did not arrive (the network went,
                // or a refusal). Marked again by the next look, at the pace of
                // the poll.
                if unread.unwrap_or(0) > 0 && self.marked_upto >= self.last_id {
                    self.marked_upto = 0;
                }
            }
            ChatEvent::Answers(list) => {
                // The service is the judge of what it has heard. Anything it
                // still hands back that we consider folded away did not reach
                // it - one attempt was lost - so ask again. Once per session
                // per answer: enough to heal a lost send, not enough to keep
                // asking an older service on every poll.
                for a in &list {
                    if self.answers_seen.contains(&a.id) && self.dismiss_asked.insert(a.id) {
                        self.send_cmd(ChatCommand::DismissAnswer { id: a.id });
                    }
                }
                self.offline = None;
                self.answers = list;
            }
            ChatEvent::DiagnosisSent => {
                self.offline = None;
                self.diagnosis_sent = true;
                // One less for today, without waiting for the next state poll:
                // the allowance shown on a form that is closing should already
                // be the allowance that remains.
                if self.reports_left > 0 {
                    self.reports_left -= 1;
                }
            }
            ChatEvent::Failed(why) => {
                self.offline = None;
                self.error = Some(why);
            }
            ChatEvent::Offline(why) => {
                // Not an error: a chat that is not there is a state, and the
                // three reasons need three different things from the user.
                self.offline = Some(why);
            }
        }
    }

    /// Written by us, as far as this side can tell.
    ///
    /// By name, which is what the wire carries. The service decides the same
    /// thing by station id and is the judge; this only avoids offering what
    /// would be refused.
    pub fn is_mine(&self, m: &ChatMessage) -> bool {
        !self.display_name.is_empty() && m.name.as_deref() == Some(self.display_name.as_str())
    }

    /// May this message still be corrected by us? See
    /// [`EDIT_WINDOW_SHOWN_SECS`] for why this closes early.
    pub fn can_edit(&self, m: &ChatMessage, now: i64) -> bool {
        self.is_mine(m) && now - m.at < EDIT_WINDOW_SHOWN_SECS
    }

    /// Everything read; the badge goes out.
    pub fn mark_read(&mut self) {
        self.unread = 0;
    }

    /// Has a report arrived at the postbox since this was last asked?
    ///
    /// Taken, not read: the form closes on it, and a flag that stays set would
    /// close the next form the moment it opens.
    /// The answers the reader has not folded away yet.
    ///
    /// What both front ends draw. Everything else about an answer - that it
    /// exists, when it came - is the service's business; whether it is still on
    /// screen is this side's.
    pub fn unread_answers(&self) -> Vec<ChatAnswer> {
        self.answers
            .iter()
            .filter(|a| !self.answers_seen.contains(&a.id))
            .cloned()
            .collect()
    }

    /// Fold one away. Idempotent.
    ///
    /// Both halves, on purpose. Locally, so the screen reacts at once and does
    /// not wait for a round trip. And on the service, because the answer was
    /// addressed to the station and not to this machine - fold it away on the
    /// desktop and the phone should not still be holding it up.
    ///
    /// An older service has no such endpoint and answers 404. Nothing breaks:
    /// the local half is then all there is, which is what it was before. That
    /// is why this does not ask what the other end can do first - a branch that
    /// only runs against one kind of service is a branch nobody tests.
    pub fn dismiss_answer(&mut self, id: i64) {
        // `insert` says whether this was news. Pressing twice - two devices, or
        // a double click - then asks the service once, which is what the line
        // above about being idempotent was always claiming.
        if self.answers_seen.insert(id) {
            self.send_cmd(ChatCommand::DismissAnswer { id });
        }
    }

    /// The ids to write down, so a restart does not undo the folding away.
    ///
    /// The model cannot reach a file - it runs the same on a desktop with a
    /// config file and on a phone with preferences - so it hands the ids over
    /// and takes them back. Sorted, so what gets written is stable and a config
    /// file does not churn.
    pub fn seen_ids(&self) -> Vec<i64> {
        let mut ids: Vec<i64> = self.answers_seen.iter().copied().collect();
        ids.sort_unstable();
        ids
    }

    /// Take back what was written down, at startup.
    pub fn restore_seen(&mut self, ids: &[i64]) {
        self.answers_seen.extend(ids.iter().copied());
    }

    pub fn take_diagnosis_sent(&mut self) -> bool {
        std::mem::take(&mut self.diagnosis_sent)
    }

    // ---- the things a user does -----------------------------------------

    pub fn consent(&mut self, display_name: &str) {
        self.error = None;
        self.send_cmd(ChatCommand::Consent {
            display_name: display_name.trim().to_string(),
            // The version THIS BUILD shows, not the one the service just said
            // it was on. Echoing the service back meant the service compared
            // its own constant with its own answer and was always satisfied -
            // so the refusal that exists to stop a consent being recorded
            // against a text the client never displayed could not fire for any
            // client that had ever fetched state, which is every client. The
            // record then said people had agreed to a text they had not seen,
            // which is worse than keeping no version at all (2026-08-16).
            text_version: CONSENT_TEXT_VERSION,
        });
        self.poll_soon();
    }

    pub fn send(&mut self, body: &str, reply_to: Option<i64>) {
        if body.trim().is_empty() {
            return;
        }
        self.error = None;
        self.send_cmd(ChatCommand::Send {
            body: body.trim().to_string(),
            reply_to,
        });
        self.poll_soon();
    }

    pub fn edit(&mut self, id: i64, body: &str) {
        if body.trim().is_empty() {
            return;
        }
        self.error = None;
        self.send_cmd(ChatCommand::Edit {
            id,
            body: body.trim().to_string(),
        });
        self.poll_soon();
    }

    pub fn leave(&mut self, delete_messages: bool) {
        self.error = None;
        self.send_cmd(ChatCommand::Leave { delete_messages });
        self.poll_soon();
    }

    /// One problem report, already cleaned and already seen by the user. The
    /// redaction happens before this: what leaves the machine has to be what was
    /// shown on screen, or the preview is theatre.
    pub fn send_diagnosis(&mut self, report: &str) {
        self.error = None;
        self.send_cmd(ChatCommand::SendDiagnosis {
            report: report.to_string(),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn msg(id: i64, name: &str, body: &str, at: i64) -> ChatMessage {
        ChatMessage {
            id,
            at,
            name: Some(name.to_string()),
            body: body.to_string(),
            reply_name: None,
            reply_text: None,
            edited: false,
        }
    }

    /// A model with somewhere for its commands to go, so a test can see what
    /// it asked the service to do rather than only what it did to itself.
    fn count_dismiss(rx: &Receiver<ChatCommand>, id: i64) -> usize {
        rx.try_iter()
            .filter(|c| *c == ChatCommand::DismissAnswer { id })
            .count()
    }

    fn wired() -> (ChatModel, Receiver<ChatCommand>) {
        let (tx, rx) = std::sync::mpsc::channel();
        let mut m = ChatModel::default();
        m.tx = Some(tx);
        (m, rx)
    }

    fn joined() -> ChatModel {
        let mut m = ChatModel::default();
        m.apply(ChatEvent::State {
            consented: true,
            display_name: Some("PA0ABC".into()),
            consent_text_version: 2,
            reports_left: 100,
            unread: None,
        });
        m
    }

    /// The station's count from the service is what the button says, and an
    /// older service leaves it to this client's own; read means the newest
    /// message on screen for five seconds with the chat open, a newer message
    /// starts the clock again, and the service hears it once (build 21).
    #[test]
    fn read_is_five_seconds_of_looking_for_every_client() {
        let mut m = joined();
        m.apply(ChatEvent::Messages { new: vec![msg(1, "PD9XYZ", "hoi", 100)], edited: vec![], unread: Some(3) });
        assert_eq!(m.unread_count(), 3, "the service's count, from another client's history too");
        let mut old = joined();
        old.apply(ChatEvent::Messages { new: vec![msg(1, "PD9XYZ", "hoi", 100)], edited: vec![], unread: None });
        assert_eq!(old.unread_count(), 1, "an older service: this client's own count");

        let t0 = Instant::now();
        m.read_while_open(true, t0);
        m.read_while_open(true, t0 + READ_AFTER - Duration::from_millis(1));
        assert_eq!((m.unread_count(), m.marked_upto), (3, 0), "not yet five seconds");
        // A newer message starts the clock again.
        m.apply(ChatEvent::Messages { new: vec![msg(2, "PD9XYZ", "nog een", 101)], edited: vec![], unread: Some(4) });
        m.read_while_open(true, t0 + READ_AFTER);
        assert_eq!(m.marked_upto, 0, "the newest message was on screen only just now");
        m.read_while_open(true, t0 + READ_AFTER * 2);
        assert_eq!((m.unread_count(), m.marked_upto), (0, 2), "read, up to the newest");
        m.read_while_open(true, t0 + READ_AFTER * 3);
        assert_eq!(m.marked_upto, 2, "once");
        // Closed: nothing is read, however long.
        m.apply(ChatEvent::Messages { new: vec![msg(3, "PD9XYZ", "derde", 102)], edited: vec![], unread: Some(1) });
        m.read_while_open(false, t0 + READ_AFTER * 4);
        m.read_while_open(false, t0 + READ_AFTER * 9);
        assert_eq!((m.unread_count(), m.marked_upto), (1, 2), "a closed chat reads nothing");
        // The service's answer to the mark.
        m.apply(ChatEvent::Unread(0));
        assert_eq!(m.unread_count(), 0);
        let src = include_str!("model.rs");
        assert_eq!(src.matches(concat!("self.read_while_open", "(open && looked_at, Instant::now());")).count(), 1, "the tick runs it, looked at and not only open");
    }

    /// A mark that did not arrive is made again by the next look (the service
    /// still counts it); another relay is another service and starts from
    /// nothing; a service that stops sending the count leaves it to this
    /// client again.
    #[test]
    fn a_lost_mark_comes_again_and_another_relay_starts_over() {
        let mut m = joined();
        m.apply(ChatEvent::Messages { new: vec![msg(1, "PD9XYZ", "hoi", 100)], edited: vec![], unread: Some(1) });
        let t0 = Instant::now();
        m.read_while_open(true, t0);
        m.read_while_open(true, t0 + READ_AFTER);
        assert_eq!(m.marked_upto, 1);
        // The mark got lost: the next poll still says 1.
        m.apply(ChatEvent::Messages { new: vec![], edited: vec![], unread: Some(1) });
        assert_eq!(m.marked_upto, 0, "not marked as far as the service knows");
        m.read_while_open(true, t0 + READ_AFTER * 2);
        assert_eq!(m.marked_upto, 1, "marked again");
        // The service says 0: nothing more to send.
        m.apply(ChatEvent::Messages { new: vec![], edited: vec![], unread: Some(0) });
        assert_eq!((m.marked_upto, m.unread_count()), (1, 0));
        // The count stops coming: this client's own count again.
        m.apply(ChatEvent::Messages { new: vec![msg(2, "PD9XYZ", "twee", 101)], edited: vec![], unread: None });
        assert_eq!(m.unread_count(), m.unread, "the service no longer says: our own");
        // Another relay: what this one held is gone, and whether we are a member
        // there is asked again.
        m.relay_seen = "wss://a.example".into();
        m.answers = vec![crate::worker::ChatAnswer { id: 1, at: 100, body: "a".into() }];
        m.last_answer_poll = Some(Instant::now());
        m.error = Some("refused by a".into());
        m.offline = Some(crate::worker::OfflineReason::Unreachable);
        m.tick("wss://b.example", None, false, false);
        assert_eq!((m.last_id, m.marked_upto, m.messages.len(), m.server_unread), (0, 0, 0, None), "another service");
        assert_eq!((m.consented, m.display_name.as_str()), (None, ""), "membership is that service's to say");
        assert!(m.answers.is_empty() && m.last_answer_poll.is_none(), "the answers are that service's too");
        assert_eq!(m.error, None, "and so is its refusal");
        assert_eq!(m.offline, None, "and its reason for being offline");
    }

    /// Typing a relay address is not another relay: the old one stays until the
    /// new address has stood still, and then the change is what it always was.
    #[test]
    fn a_relay_address_is_taken_once_it_stands_still() {
        let (tx, rx) = std::sync::mpsc::channel();
        let mut m = ChatModel::default();
        // The channels first, so no tick here starts a worker of its own.
        m.tx = Some(tx);
        m.rx = Some(std::sync::mpsc::channel().1);
        m.tick("wss://a.example", Some("t"), false, false);
        m.consented = Some(true);
        for typed in ["w", "ws", "wss", "wss://b", "wss://b.example"] {
            m.tick(typed, Some("t"), false, false);
        }
        assert_eq!((m.relay_seen.as_str(), m.consented), ("wss://a.example", Some(true)), "typing is not another relay");
        // A new worker would have replaced the planted channel, and the
        // endpoints below would not have arrived on it.
        let endpoints: Vec<Option<String>> = rx
            .try_iter()
            .filter_map(|c| match c {
                ChatCommand::Endpoint(e) => Some(e),
                _ => None,
            })
            .collect();
        let a = crate::worker::endpoint_for_relay("wss://a.example");
        assert!(!endpoints.is_empty() && endpoints.iter().all(|e| *e == a), "only the address taken is asked: {endpoints:?}");
        // Typed back to what it was: nothing changed, nothing pending.
        m.tick("wss://a.example", Some("t"), false, false);
        assert!(m.relay_pending.is_none());
        // Standing still for long enough: another relay, as before.
        m.tick("wss://b.example", Some("t"), false, false);
        m.relay_pending = Some(("wss://b.example".into(), Instant::now() - RELAY_SETTLE));
        m.tick("wss://b.example", Some("t"), false, false);
        assert_eq!((m.relay_seen.as_str(), m.consented), ("wss://b.example", None), "taken once it stood still");
        // The relay switched off is a change too, and settles the same way.
        m.tick("", None, false, false);
        assert_eq!(m.relay_seen, "wss://b.example", "not at once");
        m.relay_pending = Some((String::new(), Instant::now() - RELAY_SETTLE));
        m.tick("", None, false, false);
        assert_eq!(m.relay_seen, "", "switched off once it stood still");
        // A ticket that rotates while somebody types does not take half an
        // address.
        m.tick("wss://rel", Some("t"), false, false);
        m.tick("wss://rela", Some("rotated"), false, false);
        assert_eq!(m.relay_seen, "", "a new ticket is no reason to take what is being typed");
        // The frame that takes an address also asks it: without that, the new
        // service waits out the interval of the one before it. From no relay
        // the channel stays (nothing to forget), so it is planted and read; the
        // clock was just set, so only taking the address can ask.
        let (tx2, rx2) = std::sync::mpsc::channel();
        m.tx = Some(tx2);
        m.rx = Some(std::sync::mpsc::channel().1);
        m.last_poll = Some(Instant::now());
        m.relay_pending = Some(("wss://d.example".into(), Instant::now() - RELAY_SETTLE));
        m.tick("wss://d.example", Some("rotated"), false, false);
        assert_eq!(m.relay_seen, "wss://d.example");
        let asked = rx2.try_iter().filter(|c| matches!(c, ChatCommand::Refresh | ChatCommand::Poll { .. })).count();
        assert_eq!(asked, 1, "the frame that takes an address asks it");
    }

    /// The wait, to the millisecond: not taken one short of `RELAY_SETTLE`,
    /// taken at it; started again by every change; cut short by another ticket.
    #[test]
    fn the_wait_for_a_relay_address_is_its_length_and_starts_again() {
        let t0 = Instant::now();
        let ms = Duration::from_millis;
        let mut m = ChatModel::default();
        assert!(m.take_relay("wss://a.example", t0), "the first tick takes the setting");
        m.relay_seen = "wss://a.example".into();
        assert!(!m.take_relay("wss://b.example", t0));
        // In numbers, not in terms of the constant: a second, as its doc says.
        assert!(!m.take_relay("wss://b.example", t0 + ms(999)), "one short: not yet");
        assert!(m.take_relay("wss://b.example", t0 + ms(1000)), "stood still long enough");
        // Typing at a pace: every key starts the wait again, so half an address
        // that has been there for a second in all is not taken.
        m.relay_seen = "wss://a.example".into();
        assert!(!m.take_relay("wss://b", t0));
        assert!(!m.take_relay("wss://b.ex", t0 + ms(600)));
        assert!(!m.take_relay("wss://b.exam", t0 + ms(1200)), "the wait starts again at every key");
        assert!(m.take_relay("wss://b.exam", t0 + ms(1200) + RELAY_SETTLE));
        // The same address as taken: nothing to take, nothing waiting.
        m.relay_seen = "wss://c.example".into();
        assert!(!m.take_relay("wss://c.example", t0 + ms(400)));
        assert!(m.relay_pending.is_none());
    }

    /// The line that says membership became known: once, and what it found.
    #[test]
    fn the_membership_line_is_said_once_and_says_what_it_found() {
        use std::cell::RefCell;
        thread_local! {
            static SAID: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
        }
        struct Keep;
        impl log::Log for Keep {
            fn enabled(&self, _m: &log::Metadata) -> bool {
                true
            }
            // Thread-local, so another test logging on its own thread cannot
            // put a line in this one's reading.
            fn log(&self, r: &log::Record) {
                SAID.with(|v| v.borrow_mut().push(r.args().to_string()));
            }
            fn flush(&self) {}
        }
        // Once for the process: a second logger test would otherwise find the
        // logger taken and read nothing, without saying why.
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| {
            log::set_boxed_logger(Box::new(Keep)).expect("the only logger in this crate's tests");
            log::set_max_level(log::LevelFilter::Info);
        });
        let said = || {
            SAID.with(|v| v.borrow_mut().drain(..).filter(|l| l.contains("membership known")).collect::<Vec<String>>())
        };
        for (consented, unread, want) in [
            (true, Some(3), "chat: membership known (member), unread 3"),
            (true, Some(0), "chat: membership known (member), unread 0"),
            (true, None, "chat: membership known (member), unread not counted by the service"),
            (false, None, "chat: membership known (not a member)"),
        ] {
            let mut m = ChatModel::default();
            let evt = ChatEvent::State {
                consented,
                display_name: Some("PA0ABC".to_string()),
                consent_text_version: 2,
                reports_left: 7,
                unread,
            };
            let _ = said();
            m.apply(evt.clone());
            assert_eq!(said(), vec![want.to_string()], "want {want}");
            m.apply(evt);
            assert!(said().is_empty(), "said again while membership was already known");
        }
    }

    /// With the chat closed: membership not known yet asks the state, a member
    /// polls, a station told no asks nothing.
    #[test]
    fn a_closed_chat_asks_what_it_does_not_know() {
        let (tx, rx) = std::sync::mpsc::channel();
        let mut m = ChatModel::default();
        m.relay_seen = "wss://a.example".into();
        m.tx = Some(tx);
        m.rx = Some(std::sync::mpsc::channel().1);
        let sent = |m: &mut ChatModel, consented: Option<bool>| {
            m.consented = consented;
            m.last_poll = None;
            m.tick("wss://a.example", None, false, false);
            let cmds: Vec<ChatCommand> = rx.try_iter().filter(|c| !matches!(c, ChatCommand::Endpoint(_) | ChatCommand::Ticket(_))).collect();
            cmds
        };
        assert!(matches!(sent(&mut m, None).as_slice(), [ChatCommand::Refresh]), "not known yet: ask");
        assert!(matches!(sent(&mut m, Some(true)).as_slice(), [ChatCommand::Poll { .. }]), "a member polls");
        assert!(sent(&mut m, Some(false)).is_empty(), "told no: nothing");

        // Once per interval: a second tick right after asks nothing.
        let again = |m: &mut ChatModel, ticket: Option<&str>| {
            m.tick("wss://a.example", ticket, false, false);
            rx.try_iter().filter(|c| !matches!(c, ChatCommand::Endpoint(_) | ChatCommand::Ticket(_))).count()
        };
        m.consented = None;
        m.last_poll = None;
        assert_eq!((again(&mut m, None), again(&mut m, None)), (1, 0), "not known: asked once, not every frame");
        m.consented = Some(true);
        m.last_poll = None;
        assert_eq!((again(&mut m, None), again(&mut m, None)), (1, 0), "a member: polled once, not every frame");
        // The relay signs in: asked with the ticket at once, not half a minute
        // after the ask that had none; the same ticket again asks nothing.
        m.consented = None;
        assert_eq!(again(&mut m, Some("t1")), 1, "the ticket came: ask now");
        assert_eq!(again(&mut m, Some("t1")), 0, "the same ticket: no new ask");
        assert_eq!(again(&mut m, Some("t2")), 1, "rotated: ask now");
        // A member asks with a new ticket at once too: the count is the reason.
        m.consented = Some(true);
        assert_eq!(again(&mut m, Some("t3")), 1, "a member with a new ticket polls now");
    }

    /// Open is not looked at: the tick reads only with both.
    #[test]
    fn open_but_not_looked_at_reads_nothing() {
        let src = include_str!("model.rs");
        let body = &src[src.find(concat!("pub fn tick", "(&mut self")).unwrap()..];
        let body = &body[..body.find("\n    }\n").unwrap()];
        assert!(body.contains(concat!("self.read_while_open", "(open && looked_at, Instant::now());")));
        assert!(!body.contains(concat!("self.read_while_open", "(open, ")), "open alone reads nothing");
    }

    #[test]
    fn arriving_messages_count_as_unread_except_your_own() {
        let mut m = joined();
        m.apply(ChatEvent::Messages {
            new: vec![msg(1, "PD9XYZ", "hoi", 100), msg(2, "PA0ABC", "hallo", 101)],
            edited: vec![],
            unread: None,
        });
        assert_eq!(m.unread, 1, "only the other station's message is news");
        assert_eq!(m.last_id, 2);
        m.mark_read();
        assert_eq!(m.unread, 0);
    }

    /// A correction replaces its original in place. Appending it would show the
    /// fix as a second copy below the typo, which is worse than the typo.
    #[test]
    fn a_correction_lands_in_place_and_is_not_news() {
        let mut m = joined();
        m.apply(ChatEvent::Messages { new: vec![msg(1, "PD9XYZ", "hoi", 100)], edited: vec![], unread: None });
        m.mark_read();
        let mut fixed = msg(1, "PD9XYZ", "hoi allemaal", 100);
        fixed.edited = true;
        m.apply(ChatEvent::Messages { new: vec![], edited: vec![fixed], unread: None });
        assert_eq!(m.messages.len(), 1);
        assert_eq!(m.messages[0].body, "hoi allemaal");
        assert!(m.messages[0].edited);
        assert_eq!(m.unread, 0, "a fixed word is not new news");
    }

    /// Leaving takes the conversation off the screen with it: what is shown
    /// after a leave would be a chat you are no longer in.
    #[test]
    fn leaving_clears_what_was_on_screen() {
        let mut m = joined();
        m.apply(ChatEvent::Messages { new: vec![msg(1, "PD9XYZ", "hoi", 100)], edited: vec![], unread: None });
        m.apply(ChatEvent::State {
            consented: false,
            display_name: None,
            consent_text_version: 2,
            reports_left: 100,
            unread: None,
        });
        assert!(m.messages.is_empty());
        assert_eq!(m.last_id, 0);
        assert_eq!(m.unread, 0);
    }

    #[test]
    fn only_your_own_recent_message_offers_a_correction() {
        let m = joined();
        let mine = msg(1, "PA0ABC", "tekst", 1_000);
        let theirs = msg(2, "PD9XYZ", "tekst", 1_000);
        assert!(m.can_edit(&mine, 1_000 + 60));
        assert!(!m.can_edit(&theirs, 1_000 + 60), "not yours to fix");
        assert!(
            !m.can_edit(&mine, 1_000 + EDIT_WINDOW_SHOWN_SECS),
            "the window closes before the service's own limit"
        );
    }

    /// A report that arrived says so exactly once - the form closes on it, and
    /// a flag that stayed set would shut the next form as it opened. Its
    /// absence is what let a sent report look like nothing happening, which
    /// cost fifteen duplicate reports before anybody could report the fault.
    #[test]
    fn a_sent_report_is_announced_once() {
        let mut m = joined();
        assert!(!m.take_diagnosis_sent(), "nothing sent yet");
        m.apply(ChatEvent::DiagnosisSent);
        assert!(m.take_diagnosis_sent(), "the form is told");
        assert!(!m.take_diagnosis_sent(), "and only once");
    }

    /// The allowance drops as soon as one is accepted, so a form that stays
    /// open for another report shows what is really left.
    #[test]
    fn sending_uses_up_one_of_todays_reports() {
        let mut m = joined();
        m.apply(ChatEvent::State {
            consented: true,
            display_name: Some("PA0ABC".into()),
            consent_text_version: 2,
            reports_left: 2,
            unread: None,
        });
        m.apply(ChatEvent::DiagnosisSent);
        assert_eq!(m.reports_left, 1);
        m.apply(ChatEvent::DiagnosisSent);
        assert_eq!(m.reports_left, 0);
        // And it does not go negative when the service has not said.
        let mut unknown = ChatModel::default();
        unknown.apply(ChatEvent::DiagnosisSent);
        assert_eq!(unknown.reports_left, -1, "unknown stays unknown");
    }

    /// A message from somebody who left has no name at all; it must not read as
    /// ours just because we have no name either.
    #[test]
    fn an_anonymous_message_is_nobodys() {
        let mut m = ChatModel::default();
        let left = ChatMessage {
            id: 1,
            at: 100,
            name: None,
            body: "van iemand die weg is".into(),
            reply_name: None,
            reply_text: None,
            edited: false,
        };
        assert!(!m.is_mine(&left));
        m.display_name = "PA0ABC".into();
        assert!(!m.is_mine(&left));
    }

    /// The store holds at most what it says it holds, whatever the service
    /// sends.
    #[test]
    fn the_held_conversation_stays_bounded() {
        let mut m = joined();
        let new: Vec<ChatMessage> =
            (1..=MAX_HELD as i64 + 20).map(|i| msg(i, "PD9XYZ", "x", 100)).collect();
        m.apply(ChatEvent::Messages { new, edited: vec![], unread: None });
        assert_eq!(m.messages.len(), MAX_HELD);
        assert_eq!(m.messages[0].id, 21, "the oldest go first");
    }

    /// Folding an answer away has to survive the service handing the whole
    /// list back on the next poll, AND a restart. It survived neither: the set
    /// lived in the desktop chat panel and was built empty every time, so the
    /// answer returned within seconds of a restart - and the panel that shows
    /// them covered the conversation, which is what made it more than an
    /// annoyance (two users, 2026-08-20/21).
    #[test]
    fn a_folded_away_answer_survives_a_poll_and_a_restart() {
        use crate::worker::ChatAnswer;
        let three = || {
            vec![
                ChatAnswer { id: 1, at: 100, body: "first".into() },
                ChatAnswer { id: 2, at: 200, body: "second".into() },
                ChatAnswer { id: 3, at: 300, body: "third".into() },
            ]
        };
        let mut m = ChatModel::default();
        m.apply(ChatEvent::Answers(three()));
        assert_eq!(m.unread_answers().len(), 3);

        m.dismiss_answer(2);
        assert_eq!(
            m.unread_answers().iter().map(|a| a.id).collect::<Vec<_>>(),
            vec![1, 3],
            "the folded-away one is still on screen"
        );

        // The service is the authority and hands the whole list back every
        // poll. That must not undo the folding away.
        m.apply(ChatEvent::Answers(three()));
        assert_eq!(
            m.unread_answers().iter().map(|a| a.id).collect::<Vec<_>>(),
            vec![1, 3],
            "a poll brought the folded-away answer back"
        );

        // And a restart: the ids are written down and taken back.
        let written = m.seen_ids();
        assert_eq!(written, vec![2], "nothing was written down to restore from");
        let mut fresh = ChatModel::default();
        fresh.restore_seen(&written);
        fresh.apply(ChatEvent::Answers(three()));
        assert_eq!(
            fresh.unread_answers().iter().map(|a| a.id).collect::<Vec<_>>(),
            vec![1, 3],
            "a restart brought the folded-away answer back"
        );

        // A NEW answer still shows - that is why ids are kept and not a
        // high-water mark.
        let mut with_new = three();
        with_new.push(ChatAnswer { id: 4, at: 400, body: "fourth".into() });
        fresh.apply(ChatEvent::Answers(with_new));
        assert!(
            fresh.unread_answers().iter().any(|a| a.id == 4),
            "a new answer must still arrive on screen"
        );
    }

    /// A refusal that has been lifted must leave the screen on its own.
    ///
    /// It did not: the message was cleared only when the operator acted, so a
    /// ban that was taken off left "you have been removed by the
    /// administrator" standing while the chat was working again. The poll
    /// coming back IS the news, and it has to be able to deliver it.
    #[test]
    fn a_refusal_clears_itself_once_the_service_answers_again() {
        let mut m = joined();
        m.apply(ChatEvent::Failed(
            "you have been removed from the chat by the administrator".into(),
        ));
        assert!(m.error.is_some(), "the refusal is shown");

        m.apply(ChatEvent::State {
            consented: true,
            display_name: Some("PA0ABC".into()),
            consent_text_version: 3,
            reports_left: 5,
            unread: None,
        });
        assert_eq!(m.error, None, "and it goes when the service answers again");
    }

    /// Without needing the operator to type anything first, which was the old
    /// way out and is not one: somebody who has just been told they are out
    /// does not try again to find out whether they still are.
    #[test]
    fn nobody_has_to_type_to_find_out_the_refusal_is_over() {
        let mut m = joined();
        m.apply(ChatEvent::Failed("no".into()));
        m.apply(ChatEvent::State {
            consented: true,
            display_name: None,
            consent_text_version: 3,
            reports_left: 5,
            unread: None,
        });
        assert_eq!(m.error, None);
    }

    /// The path the operator actually walks, which the first fix missed: a
    /// member polls for messages and never asks for state, so mending the
    /// state arm mended the arm that does not run for them.
    #[test]
    fn a_lifted_ban_clears_on_the_next_batch_of_messages() {
        let mut m = joined();
        m.apply(ChatEvent::Failed(
            "you have been removed from the chat by the administrator".into(),
        ));
        assert!(m.error.is_some());

        // Nothing new was said while they were out - an empty batch is still
        // an answer, and it is the commonest one.
        m.apply(ChatEvent::Messages { new: vec![], edited: vec![], unread: None });
        assert_eq!(m.error, None, "an answer is an answer, even an empty one");
    }

    /// Polling for answers to a problem report is an answer too.
    #[test]
    fn any_reply_from_the_service_ends_the_refusal() {
        let mut m = joined();
        m.apply(ChatEvent::Failed("no".into()));
        m.apply(ChatEvent::Answers(vec![]));
        assert_eq!(m.error, None);
    }

    /// And the two that must NOT clear it, or a refusal would flash past
    /// unread.
    #[test]
    fn a_refusal_and_a_silence_leave_it_standing() {
        let mut m = joined();
        m.apply(ChatEvent::Failed("out you go".into()));
        m.apply(ChatEvent::Offline(OfflineReason::Unreachable));
        assert_eq!(m.error.as_deref(), Some("out you go"));
    }

    /// Folding an answer away must not quietly clear an error that is standing
    /// on screen for another reason. apply() wipes the error for every event
    /// that is not a failure, and NoChange slipped through that.
    #[test]
    fn folding_an_answer_away_does_not_wipe_a_standing_error() {
        let (mut m, _rx) = wired();
        m.apply(ChatEvent::Failed("er ging iets mis".into()));
        assert_eq!(m.error.as_deref(), Some("er ging iets mis"), "precondition");

        m.apply(ChatEvent::NoChange);

        assert_eq!(
            m.error.as_deref(),
            Some("er ging iets mis"),
            "an action without effect must not clear a message"
        );
    }

    /// The hole this closes: send once, fail once, and it was never tried again.
    /// The service's own list is the judge - if it still hands back an answer we
    /// consider folded away, it did not hear us, and we say it again.
    #[test]
    fn an_answer_the_service_still_lists_is_asked_away_again() {
        let (mut m, rx) = wired();
        m.apply(ChatEvent::Answers(vec![ChatAnswer { id: 2, at: 0, body: "x".into() }]));
        m.dismiss_answer(2);
        let _ = rx.try_iter().count(); // the first attempt, the one that "failed"

        // The service sends it again: it knows nothing of this.
        m.apply(ChatEvent::Answers(vec![ChatAnswer { id: 2, at: 0, body: "x".into() }]));

        let after_first = count_dismiss(&rx, 2);
        assert_eq!(after_first, 1, "ask once more, the service did not hear it");

        // And then it stops. Without these two rounds a suite stays green while the
        // client asks again on every fetch - against an older service a 404 per dismissed
        // answer per poll, which is exactly what the limit had to prevent.
        m.apply(ChatEvent::Answers(vec![ChatAnswer { id: 2, at: 0, body: "x".into() }]));
        m.apply(ChatEvent::Answers(vec![ChatAnswer { id: 2, at: 0, body: "x".into() }]));
        assert_eq!(count_dismiss(&rx, 2), 0, "repeat once per session, not on every fetch");
    }

    /// The doc on dismiss_answer says idempotent, and locally it was. The
    /// command was not: pressing twice sent twice.
    #[test]
    fn folding_the_same_answer_away_twice_asks_once() {
        let (mut m, rx) = wired();
        m.apply(ChatEvent::Answers(vec![ChatAnswer { id: 2, at: 0, body: "x".into() }]));
        m.dismiss_answer(2);
        m.dismiss_answer(2);
        let sent: Vec<ChatCommand> = rx.try_iter().collect();
        let n = sent.iter().filter(|c| **c == ChatCommand::DismissAnswer { id: 2 }).count();
        assert_eq!(n, 1, "asking once is enough: {sent:?}");
    }

    /// Folding an answer away is a decision about the station, not about this
    /// machine. So it goes to the service as well as into the local list: the
    /// phone should not still be showing what was dealt with on the desktop.
    ///
    /// Both, not either. An older service has no such endpoint, and then the
    /// local half is all there is - which is exactly what it did before.
    #[test]
    fn putting_an_answer_aside_also_tells_the_service() {
        let (mut m, rx) = wired();
        m.apply(ChatEvent::Answers(vec![ChatAnswer {
            id: 2,
            at: 0,
            body: "een antwoord".into(),
        }]));
        assert_eq!(m.unread_answers().len(), 1, "precondition: it is there");

        m.dismiss_answer(2);

        assert!(m.unread_answers().is_empty(), "off this screen");
        let sent: Vec<ChatCommand> = rx.try_iter().collect();
        assert!(
            sent.contains(&ChatCommand::DismissAnswer { id: 2 }),
            "and the service hears it too: {:?}",
            sent
        );
    }

}
