// SPDX-License-Identifier: GPL-2.0-or-later
//! The client's side of the live buffer view (2.14.2-dev build 5): when the
//! heartbeats ask for it, the arithmetic of its buffers 1 and the playback
//! ring, and the history over the last 30 seconds that both the desktop and
//! the phone draw (`LiveBuffers`). The server's side is
//! `sdr-remote-server/src/buffer_view.rs`.
//!
//! Transmit: buffer 1 in this client (the microphone's ring and the frame
//! accumulator, against the operating system's multitasking), buffer 2 on the
//! server (the jitter buffer that takes the network's unevenness; its target
//! dotted) and buffer 3 towards the radio (the TCI ring for Thetis or
//! hpsdr-rs, the sound card's queue for a radio slot). Receive: this client's
//! jitter buffer and its playback ring, and before them the server's receive
//! buffer (build 17: the audio of the radio software waiting for a full
//! frame). The moments buffer 2 caught up are ticks on the time axis.
//!
//! Buffers 2 and 3 come from the server, and only while the view is drawn: the
//! drawing asks for them (`Command::WantBufferView`), and when it stops being
//! drawn the ask lapses by itself.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use sdr_remote_core::protocol::Capabilities;

use crate::state::RadioState;

/// How long one `Command::WantBufferView` keeps the ask standing. The screen
/// sends it again well within this while the view is drawn; three heartbeats.
pub const BUFFER_VIEW_ASK_FOR: Duration = Duration::from_millis(1500);

/// The capabilities a heartbeat carries: the power of a Tune always, the buffer
/// view while it is asked for, its receive buffer with it (build 17).
pub fn heartbeat_capabilities(wanted_until: Option<Instant>, now: Instant) -> Capabilities {
    let always = Capabilities::NONE.with(Capabilities::TUNE_POWER);
    if wanted_until.is_some_and(|until| now < until) {
        always.with(Capabilities::BUFFER_VIEW).with(Capabilities::RX_BUFFER_VIEW)
    } else {
        always
    }
}

/// Samples (interleaved over `channels`) at `rate` Hz, in whole ms.
pub fn samples_to_ms(samples: usize, rate: u32, channels: u32) -> u32 {
    let per_ms = (rate as u64 * channels.max(1) as u64 / 1000).max(1);
    (samples as u64 / per_ms).min(u32::MAX as u64) as u32
}

/// The time the view spans.
pub const SPAN: Duration = Duration::from_secs(30);
/// One point per this.
pub const STEP: Duration = Duration::from_millis(100);
/// How often the drawing asks again (well within `BUFFER_VIEW_ASK_FOR`).
pub const ASK_EVERY: Duration = Duration::from_millis(500);
/// How long the last receive value of the server still stands for a point:
/// its packets come every ~100 ms, as the points, and one that comes just
/// after a point is not a gap in the line.
const RX_HOLD: Duration = Duration::from_millis(300);
/// A frame of the jitter buffers, in ms: the network's frame.
const FRAME_MS: f32 = sdr_remote_core::FRAME_DURATION_MS as f32;

/// One point of the view: `None` where there is no measure.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    pub at: Option<Instant>,
    pub b1: Option<f32>,
    pub b2: Option<f32>,
    pub b2_target: Option<f32>,
    pub b3: Option<f32>,
    /// The server's receive buffer; `None` from a server that does not send
    /// it, and when none came for `RX_HOLD`.
    pub rx_server: Option<f32>,
    pub rx_jitter: f32,
    pub rx_ring: f32,
    /// Buffer 2 caught up since the point before.
    pub caught_up: bool,
}

/// The history the view draws, fed from the engine's state.
#[derive(Default)]
pub struct LiveBuffers {
    points: VecDeque<Point>,
    last_point: Option<Instant>,
    last_seq: u32,
    /// The transmit chain of the last packet, and its running totals.
    last_totals: Option<(usize, u64)>,
    pending_tx: Option<(f32, f32, Option<f32>)>,
    pending_caught_up: bool,
    /// The server's receive buffer: the count of the last packet seen, the
    /// highest of the step, and the last value with when it came.
    last_rx_seq: u32,
    pending_rx: Option<f32>,
    last_rx: Option<(f32, Instant)>,
    last_ask: Option<Instant>,
    server_sends: bool,
    /// A server answered in this session; without one there is nothing to
    /// say about what it sends.
    server_known: bool,
    /// The session the points are of (`RadioState::session_generation`).
    generation: Option<u64>,
}

impl LiveBuffers {
    /// Every frame, whether the view is open or not: cheap, and the view has
    /// its history when it opens.
    pub fn feed(&mut self, state: &RadioState, now: Instant) {
        // A new session, perhaps of another server: its buffers are not the
        // ones drawn so far.
        if self.generation != Some(state.session_generation) {
            if self.generation.is_some() {
                self.points.clear();
                self.pending_caught_up = false;
                self.pending_tx = None;
                self.last_totals = None;
                self.pending_rx = None;
                self.last_rx = None;
            }
            self.generation = Some(state.session_generation);
        }
        self.server_sends = state.server_buffer_view;
        self.server_known = state.server_build != sdr_remote_core::protocol::PeerBuild::Unknown;
        // The session was forgotten (another server, or none): its totals
        // and a half-filled step are not this server's.
        if state.buffer_view.is_none() {
            self.last_totals = None;
            self.pending_tx = None;
        }
        if state.rx_buffer_view_ms.is_none() {
            self.pending_rx = None;
            self.last_rx = None;
        }
        if state.rx_buffer_view_seq != self.last_rx_seq {
            self.last_rx_seq = state.rx_buffer_view_seq;
            if let Some(ms) = state.rx_buffer_view_ms {
                let ms = ms as f32;
                self.pending_rx = Some(self.pending_rx.map_or(ms, |p| p.max(ms)));
                self.last_rx = Some((ms, now));
            }
        }
        if state.buffer_view_seq != self.last_seq {
            self.last_seq = state.buffer_view_seq;
            // The newest packet; it names the chain that transmits.
            if let Some(p) = state.buffer_view {
                let (b2, target) = (p.depth_frames as f32 * FRAME_MS, p.target_frames as f32 * FRAME_MS);
                let b3 = p.lead_ms.map(|l| l as f32);
                self.pending_tx = Some(match self.pending_tx {
                    Some((d, t, l)) => (d.max(b2), t.max(target), match (l, b3) { (Some(a), Some(b)) => Some(a.max(b)), (a, b) => a.or(b) }),
                    None => (b2, target, b3),
                });
                let totals = p.in_pause as u64 + p.by_fallback as u64;
                if let Some((chain, before)) = self.last_totals {
                    if chain == p.target.index() && totals > before {
                        self.pending_caught_up = true;
                    }
                }
                self.last_totals = Some((p.target.index(), totals));
            }
        }
        if self.last_point.is_some_and(|t| now.saturating_duration_since(t) < STEP) {
            return;
        }
        self.last_point = Some(now);
        let tx = self.pending_tx.take();
        let rx_server = self.pending_rx.take().or_else(|| {
            self.last_rx.and_then(|(ms, at)| (now.saturating_duration_since(at) <= RX_HOLD).then_some(ms))
        });
        self.points.push_back(Point {
            at: Some(now),
            b1: if tx.is_some() { state.capture_backlog_ms.map(|ms| ms as f32) } else { None },
            b2: tx.map(|t| t.0),
            b2_target: tx.map(|t| t.1),
            b3: tx.and_then(|t| t.2),
            rx_server,
            rx_jitter: state.buffer_depth as f32 * FRAME_MS,
            rx_ring: state.playback_ring_ms as f32,
            caught_up: std::mem::take(&mut self.pending_caught_up),
        });
        while self.points.front().and_then(|p| p.at).is_some_and(|t| now.saturating_duration_since(t) > SPAN) {
            self.points.pop_front();
        }
    }

    /// Whether the drawing should ask again now; it is drawn, so it wants them.
    pub fn ask_due(&mut self, now: Instant) -> bool {
        if self.last_ask.is_some_and(|t| now.saturating_duration_since(t) < ASK_EVERY) {
            return false;
        }
        self.last_ask = Some(now);
        true
    }

    /// The points of the last `SPAN`, oldest first.
    pub fn points(&self) -> impl Iterator<Item = &Point> {
        self.points.iter()
    }

    /// The newest point, or an empty one.
    pub fn last(&self) -> Point {
        self.points.back().copied().unwrap_or_default()
    }

    /// The server answered but does not send the view (an older version):
    /// the drawing says so instead of waiting for lines that never come.
    pub fn server_does_not_send(&self) -> bool {
        self.server_known && !self.server_sends
    }

    /// The top of the scale in ms: the highest value drawn, at least 100,
    /// rounded up to 50.
    pub fn top_ms(&self) -> f32 {
        let top = self.points.iter().flat_map(|p| [p.b1, p.b2, p.b2_target, p.b3, p.rx_server, Some(p.rx_jitter), Some(p.rx_ring)])
            .flatten().fold(100.0f32, f32::max);
        (top / 50.0).ceil() * 50.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn packet(depth: u8, target: u8, lead: Option<u16>, in_pause: u32) -> sdr_remote_core::protocol::BufferViewPacket {
        sdr_remote_core::protocol::BufferViewPacket {
            target: sdr_remote_core::protocol::BufferViewTarget::Thetis, target_frames: target, depth_frames: depth,
            lead_ms: lead, in_pause, by_fallback: 0, thrown: 0,
        }
    }

    /// A packet becomes a point in ms, the highest of a step; a step without
    /// one has no transmit values (a gap in the lines, not a zero); a rise in
    /// the running totals is a tick; the view keeps 30 seconds.
    #[test]
    fn the_view_draws_what_the_state_says() {
        let mut s = RadioState::default();
        let mut v = LiveBuffers::default();
        let t0 = Instant::now();
        s.server_buffer_view = true;
        s.capture_backlog_ms = Some(7);
        s.buffer_depth = 3;
        s.playback_ring_ms = 45;
        s.buffer_view = Some(packet(4, 3, Some(5), 10));
        s.buffer_view_seq = 1;
        v.feed(&s, t0);
        let p = v.last();
        assert_eq!((p.b1, p.b2, p.b2_target, p.b3), (Some(7.0), Some(80.0), Some(60.0), Some(5.0)));
        assert_eq!((p.rx_jitter, p.rx_ring, p.caught_up), (60.0, 45.0, false));
        assert_eq!(v.top_ms(), 100.0, "at least 100");
        assert_eq!(LiveBuffers::default().top_ms(), 100.0, "the floor, also with nothing drawn");
        s.buffer_view = Some(packet(6, 3, Some(9), 11));
        s.buffer_view_seq = 2;
        v.feed(&s, t0 + Duration::from_millis(50));
        s.buffer_view = Some(packet(2, 3, Some(4), 11));
        s.buffer_view_seq = 3;
        v.feed(&s, t0 + STEP);
        let p = v.last();
        assert_eq!((p.b2, p.b3, p.caught_up), (Some(120.0), Some(9.0), true), "the highest of the step, and a catch-up tick");
        assert_eq!(v.top_ms(), 150.0, "120 rounded up to 50");
        v.feed(&s, t0 + STEP * 2);
        let p = v.last();
        assert_eq!((p.b1, p.b2, p.b3), (None, None, None), "no packet: no transmit values");
        v.feed(&s, t0 + SPAN + STEP * 3);
        assert!(v.points().count() <= 2, "older than the span is gone");
        assert!(v.ask_due(t0) && !v.ask_due(t0 + Duration::from_millis(100)) && v.ask_due(t0 + ASK_EVERY));
        // Totals that go down within a session are no catch-up.
        let t1 = t0 + SPAN * 2;
        s.buffer_view = Some(packet(2, 3, None, 5));
        s.buffer_view_seq = 4;
        v.feed(&s, t1);
        assert!(!v.last().caught_up, "a fall is not a rise");
        // Another server, whose totals stand higher: its first packet is no
        // catch-up either, for the session before was forgotten.
        let _ = s.forget_session();
        v.feed(&s, t1 + STEP);
        s.buffer_view = Some(packet(2, 3, None, 500));
        s.buffer_view_seq = 1;
        v.feed(&s, t1 + STEP * 2);
        assert!(!v.last().caught_up, "the totals of the server before are not this one's");
        // What the view says about the server: nothing without one, the older
        // version only after an answer without the bit.
        assert!(!v.server_does_not_send(), "no server: nothing to say");
        s.server_build = sdr_remote_core::protocol::PeerBuild::Older;
        v.feed(&s, t1 + STEP * 3);
        assert!(v.server_does_not_send(), "an older server");
        s.server_buffer_view = true;
        v.feed(&s, t1 + STEP * 4);
        assert!(!v.server_does_not_send());
        // A new session: the points of the one before are gone, also those
        // with transmit values.
        s.buffer_view = Some(packet(4, 3, Some(5), 0));
        s.buffer_view_seq = 2;
        v.feed(&s, t1 + STEP * 5);
        assert!(v.points().any(|p| p.b2.is_some()));
        // A catch-up of the old session that is waiting for its point (inside
        // the step) is not drawn on the first point of the new one.
        s.buffer_view = Some(packet(4, 3, Some(5), 9));
        s.buffer_view_seq = 3;
        v.feed(&s, t1 + STEP * 5 + Duration::from_millis(10));
        s.session_generation += 1;
        v.feed(&s, t1 + STEP * 6);
        assert_eq!(v.points().count(), 1, "only the point of the new session");
        assert!(v.points().all(|p| p.b2.is_none()));
        assert!(!v.last().caught_up, "the old session's catch-up");
        // The totals of the old session are forgotten with it: a first packet
        // of the new one with higher totals is no catch-up.
        s.buffer_view = Some(packet(4, 3, Some(5), 900));
        s.buffer_view_seq = 4;
        v.feed(&s, t1 + STEP * 7);
        assert!(!v.last().caught_up, "the old session's totals");
    }

    /// The server's receive buffer: the highest of a step; held for a point
    /// or two when the next packet comes just after it, then a gap; gone with
    /// the session; and from a server that sends none, none. The engine keeps
    /// only the radio software's.
    #[test]
    fn the_receive_buffer_of_the_server_is_drawn_while_it_comes() {
        let mut s = RadioState::default();
        let mut v = LiveBuffers::default();
        let t0 = Instant::now();
        v.feed(&s, t0);
        assert_eq!(v.last().rx_server, None, "no server value: a gap, not a zero");
        s.rx_buffer_view_ms = Some(25);
        s.rx_buffer_view_seq = 1;
        v.feed(&s, t0 + STEP);
        s.rx_buffer_view_ms = Some(40);
        s.rx_buffer_view_seq = 2;
        v.feed(&s, t0 + STEP + Duration::from_millis(30));
        s.rx_buffer_view_ms = Some(10);
        s.rx_buffer_view_seq = 3;
        v.feed(&s, t0 + STEP * 2);
        assert_eq!(v.last().rx_server, Some(40.0), "the highest of the step");
        v.feed(&s, t0 + STEP * 3);
        assert_eq!(v.last().rx_server, Some(10.0), "no packet in this step: the last one still stands");
        v.feed(&s, t0 + STEP * 6);
        assert_eq!(v.last().rx_server, None, "none for longer than the hold: a gap");
        s.rx_buffer_view_ms = Some(30);
        s.rx_buffer_view_seq = 4;
        v.feed(&s, t0 + STEP * 7);
        assert_eq!(v.last().rx_server, Some(30.0));
        assert!(v.top_ms() >= 100.0);
        // The session goes: the value of the one before is not drawn in the next.
        let _ = s.forget_session();
        assert_eq!(s.rx_buffer_view_ms, None);
        v.feed(&s, t0 + STEP * 8);
        assert_eq!(v.last().rx_server, None, "the last server's receive buffer");
        // A second session, and the count starting again: its first packet is drawn.
        s.session_generation += 1;
        s.rx_buffer_view_ms = Some(20);
        s.rx_buffer_view_seq = 1;
        v.feed(&s, t0 + STEP * 9);
        assert_eq!(v.last().rx_server, Some(20.0), "the count of the new session moved");
        // A new session without the value going empty first (the screen did not
        // sample between): the value of the session before is not drawn.
        s.session_generation += 1;
        v.feed(&s, t0 + STEP * 10);
        assert_eq!(v.last().rx_server, None, "the receive value of the session before");
        let engine = &sdr_remote_core::source_text::production_code(include_str!("engine.rs"));
        assert_eq!(engine.matches("if pkt.target == sdr_remote_core::protocol::BufferViewTarget::Thetis {
                                state.rx_buffer_view_ms = Some(pkt.fill_ms);").count(), 1);
    }

    /// Both positions: asked for while the screen keeps sending, not after.
    #[test]
    fn the_heartbeat_asks_only_while_the_view_is_drawn() {
        let t0 = Instant::now();
        assert_eq!(heartbeat_capabilities(None, t0), Capabilities::NONE.with(Capabilities::TUNE_POWER));
        let until = Some(t0 + BUFFER_VIEW_ASK_FOR);
        assert!(heartbeat_capabilities(until, t0).has(Capabilities::BUFFER_VIEW));
        assert!(heartbeat_capabilities(until, t0).has(Capabilities::RX_BUFFER_VIEW), "the receive buffer with it");
        assert!(!heartbeat_capabilities(until, t0 + BUFFER_VIEW_ASK_FOR).has(Capabilities::RX_BUFFER_VIEW), "lapsed with it");
        assert!(!heartbeat_capabilities(until, t0 + BUFFER_VIEW_ASK_FOR).has(Capabilities::BUFFER_VIEW), "lapsed");
        for asked in [None, until] {
            assert!(heartbeat_capabilities(asked, t0).has(Capabilities::TUNE_POWER), "and the power of a Tune always");
        }
        assert_eq!(samples_to_ms(960, 48_000, 1), 20);
        assert_eq!(samples_to_ms(1920, 48_000, 2), 20, "a stereo ring holds two samples per instant");
        assert_eq!(samples_to_ms(0, 0, 0), 0, "no rate: no division by zero");
        let engine = &sdr_remote_core::source_text::production_code(include_str!("engine.rs"));
        assert_eq!(engine.matches("capabilities: crate::buffer_view::heartbeat_capabilities(buffer_view_wanted_until, Instant::now()),").count(), 1);
        assert_eq!(engine.matches("state.buffer_view = Some(pkt);").count(), 1);
        // The other links of the subscription and of the signed AGC gain: the
        // screen's ask is kept, the server's two bits are read from every ack,
        // and the gain is held at the floor that server allows.
        for wired in [
            "Command::WantBufferView => {\n                        buffer_view_wanted_until = Some(Instant::now() + crate::buffer_view::BUFFER_VIEW_ASK_FOR);",
            "state.server_signed_agc_gain = ack.capabilities.has(\n                                sdr_remote_core::protocol::Capabilities::SIGNED_AGC_GAIN,\n                            );",
            "state.server_buffer_view = ack.capabilities.has(\n                                sdr_remote_core::protocol::Capabilities::BUFFER_VIEW,\n                            );",
            "ControlId::AgcGain | ControlId::Rx2AgcGain => (value as i16)\n                                .max(sdr_remote_core::agc_gain_floor(state.server_signed_agc_gain)) as u16,",
            // The server's report of the gain read back with its sign (the
            // server's push is pinned in its `tci.rs`).
            "ControlId::AgcGain => state.agc_gain = ctrl.value as i16,",
            "ControlId::Rx2AgcGain => state.rx2_agc_gain = ctrl.value as i16,",
        ] {
            assert_eq!(engine.matches(wired).count(), 1, "in the engine: {wired}");
        }
    }
}
