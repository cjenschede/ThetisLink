// SPDX-License-Identifier: GPL-2.0-or-later
//! The live view of the transmit buffers (2.14.2-dev build 5): what the
//! clients' server screen draws as buffer 2 (the jitter buffer that takes the
//! network's unevenness) and buffer 3 (what waits for the radio).
//!
//! The playout step (`tx_recover::play_tick`, Thetis's and a radio's alike)
//! notes its numbers here after every tick: atomics only, nothing allocated and
//! no lock on the transmit path. A slow tick in the network loop takes them,
//! about ten times a second, and sends them only to clients that ask for them
//! in their heartbeat (`Capabilities::BUFFER_VIEW`). The numbers are those of
//! the ten-second log lines (`TxLoss`, `PauseTrim`), so the view and the log
//! cannot tell two stories.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use sdr_remote_core::protocol::{BufferViewPacket, BufferViewTarget, RxBufferViewPacket};

/// A client that stopped asking (its view left the screen, or it went) is
/// dropped this long after its last heartbeat with the bit.
const ASKED_FOR: Duration = Duration::from_secs(2);
/// No lead measured in the interval.
const NO_LEAD: u32 = u32::MAX;

/// The TCI ring Thetis's audio waits in runs at 48 kHz: samples per ms.
pub const THETIS_RING_SAMPLES_PER_MS: u64 = 48;

#[derive(Default)]
struct Slot {
    /// The highest target in the interval; 0 when no tick was noted, for every
    /// noted tick has a target of at least `TX_MIN_DEPTH`.
    target_max: AtomicU32,
    depth_max: AtomicU32,
    /// The highest lead in the interval in ms, `NO_LEAD` when none was noted.
    lead_max: AtomicU32,
    lead_seen: AtomicU32,
    in_pause: AtomicU64,
    by_fallback: AtomicU64,
    thrown: AtomicU64,
}

/// The three transmit chains' buffers, shared by their playout steps and the
/// network loop; and the receive buffers (build 17), noted by the receive
/// loop. Today only the radio software's notes one: the client's receive lines
/// are of its stream.
pub struct BufferViews {
    slots: [Slot; 3],
    /// The highest receive fill of the interval in ms per target, `NO_RX`
    /// when none was noted.
    rx_max: [AtomicU32; 3],
}

/// No receive fill noted in the interval.
const NO_RX: u32 = u32::MAX;

impl Default for BufferViews {
    fn default() -> Self {
        let v = BufferViews { slots: Default::default(), rx_max: Default::default() };
        for s in &v.slots {
            s.lead_max.store(NO_LEAD, Ordering::Relaxed);
        }
        for r in &v.rx_max {
            r.store(NO_RX, Ordering::Relaxed);
        }
        v
    }
}

/// What one playout tick saw.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Noted {
    pub target_frames: u32,
    pub depth_frames: u32,
    pub lead_ms: Option<u64>,
    /// Running totals: let go in a pause, by the fallback, thrown away above the cap.
    pub in_pause: u64,
    pub by_fallback: u64,
    pub thrown: u64,
}

impl BufferViews {
    /// After a playout tick. Atomics only.
    pub fn note(&self, target: BufferViewTarget, n: Noted) {
        let s = &self.slots[target.index()];
        s.target_max.fetch_max(n.target_frames, Ordering::Relaxed);
        s.depth_max.fetch_max(n.depth_frames, Ordering::Relaxed);
        if let Some(lead) = n.lead_ms {
            let lead = lead.min(NO_LEAD as u64 - 1) as u32;
            if s.lead_seen.swap(1, Ordering::Relaxed) == 0 {
                s.lead_max.store(lead, Ordering::Relaxed);
            } else {
                s.lead_max.fetch_max(lead, Ordering::Relaxed);
            }
        }
        s.in_pause.store(n.in_pause, Ordering::Relaxed);
        s.by_fallback.store(n.by_fallback, Ordering::Relaxed);
        s.thrown.store(n.thrown, Ordering::Relaxed);
    }

    /// After a receive tick: the fill in ms. Atomics only.
    pub fn note_rx(&self, target: BufferViewTarget, fill_ms: usize) {
        let ms = (fill_ms as u64).min(NO_RX as u64 - 1) as u32;
        let r = &self.rx_max[target.index()];
        // The first of the interval replaces "none"; after it the highest.
        if r.compare_exchange(NO_RX, ms, Ordering::Relaxed, Ordering::Relaxed).is_err() {
            r.fetch_max(ms, Ordering::Relaxed);
        }
    }

    /// The receive interval of every target noted since the last take, reset
    /// for the next one; a target without a note sends nothing.
    pub fn take_rx(&self) -> Vec<RxBufferViewPacket> {
        BufferViewTarget::ALL
            .iter()
            .filter_map(|&target| {
                let ms = self.rx_max[target.index()].swap(NO_RX, Ordering::Relaxed);
                (ms != NO_RX).then(|| RxBufferViewPacket { target, fill_ms: ms.min(u16::MAX as u32) as u16 })
            })
            .collect()
    }

    /// The interval of every target noted since the last take, its highest
    /// values reset for the next one. From the slow tick only, also without
    /// askers, so the first packet after a view opens holds one interval.
    pub fn take(&self) -> Vec<BufferViewPacket> {
        BufferViewTarget::ALL
            .iter()
            .filter_map(|&target| {
                let s = &self.slots[target.index()];
                // Every highest value is reset before the slot is judged, so
                // nothing of this interval is left for the next one.
                let target_frames = s.target_max.swap(0, Ordering::Relaxed);
                let depth_frames = s.depth_max.swap(0, Ordering::Relaxed);
                let lead = if s.lead_seen.swap(0, Ordering::Relaxed) == 1 {
                    s.lead_max.swap(NO_LEAD, Ordering::Relaxed)
                } else {
                    NO_LEAD
                };
                // No tick noted since the last take: the chain sent nothing in
                // this interval. Not a packet of zeros, which would draw a
                // target buffer 2 can never have.
                if target_frames == 0 {
                    return None;
                }
                Some(BufferViewPacket {
                    target,
                    target_frames: target_frames.min(255) as u8,
                    depth_frames: depth_frames.min(255) as u8,
                    lead_ms: (lead != NO_LEAD).then(|| lead.min(u16::MAX as u32 - 1) as u16),
                    in_pause: s.in_pause.load(Ordering::Relaxed).min(u32::MAX as u64) as u32,
                    by_fallback: s.by_fallback.load(Ordering::Relaxed).min(u32::MAX as u64) as u32,
                    thrown: s.thrown.load(Ordering::Relaxed).min(u32::MAX as u64) as u32,
                })
            })
            .collect()
    }
}

/// Whether a playout tick belongs to a transmission: it played audio, or the
/// buffer holds some. Between overs neither, so the view goes quiet.
pub fn transmitting(played_audio: bool, depth_frames: usize) -> bool {
    played_audio || depth_frames > 0
}

/// Which view a chain's transmit task notes in.
pub fn target_of(t: crate::session::TxTarget) -> BufferViewTarget {
    match t {
        crate::session::TxTarget::Thetis => BufferViewTarget::Thetis,
        crate::session::TxTarget::Yaesu1 => BufferViewTarget::Radio1,
        crate::session::TxTarget::Yaesu2 => BufferViewTarget::Radio2,
    }
}

/// The clients that asked for the view in their last heartbeats.
#[derive(Default)]
pub struct Askers(HashMap<SocketAddr, Instant>);

impl Askers {
    /// On every heartbeat: the client's bit, as it stands now.
    pub fn heartbeat(&mut self, addr: SocketAddr, asks: bool, now: Instant) {
        if asks {
            self.0.insert(addr, now);
        } else {
            self.0.remove(&addr);
        }
    }

    /// Those still asking; the rest are forgotten.
    pub fn current(&mut self, now: Instant) -> Vec<SocketAddr> {
        self.0.retain(|_, at| now.saturating_duration_since(*at) <= ASKED_FOR);
        self.0.keys().copied().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn noted(target_frames: u32, depth_frames: u32, lead_ms: Option<u64>) -> Noted {
        Noted { target_frames, depth_frames, lead_ms, in_pause: 4, by_fallback: 1, thrown: 0 }
    }

    /// The highest values of an interval, reset after each take; the running
    /// totals as the step said them; an interval without a noted tick sends
    /// nothing, not zeros.
    #[test]
    fn an_interval_gives_its_highest_values_and_then_starts_again() {
        let v = BufferViews::default();
        assert!(v.take().is_empty(), "nothing transmitted");
        v.note(BufferViewTarget::Thetis, noted(3, 5, Some(5)));
        v.note(BufferViewTarget::Thetis, noted(4, 2, Some(12)));
        v.note(BufferViewTarget::Thetis, noted(3, 3, Some(1)));
        let p = v.take();
        assert_eq!(p.len(), 1);
        assert_eq!((p[0].target, p[0].target_frames, p[0].depth_frames, p[0].lead_ms), (BufferViewTarget::Thetis, 4, 5, Some(12)));
        assert_eq!((p[0].in_pause, p[0].by_fallback, p[0].thrown), (4, 1, 0));
        v.note(BufferViewTarget::Thetis, noted(2, 1, None));
        let p = v.take();
        assert_eq!((p[0].target_frames, p[0].depth_frames, p[0].lead_ms), (2, 1, None), "the interval before is forgotten");
        // The take after the last tick: the chain stopped. Not a packet with
        // target 0, which buffer 2 can never have.
        assert!(v.take().is_empty(), "stopped transmitting");
        assert!(v.take().is_empty(), "and stays stopped");
        // What "nothing noted" rests on: a transmit buffer's target is never 0.
        assert!(sdr_remote_core::jitter::TX_MIN_DEPTH > 0);
        // Each target its own slot.
        v.note(BufferViewTarget::Radio2, noted(6, 7, Some(40)));
        let p = v.take();
        assert_eq!(p.len(), 1);
        assert_eq!((p[0].target, p[0].depth_frames), (BufferViewTarget::Radio2, 7));
        // Each chain notes in its own slot.
        assert_eq!(target_of(crate::session::TxTarget::Yaesu1), BufferViewTarget::Radio1);
        assert_eq!(target_of(crate::session::TxTarget::Yaesu2), BufferViewTarget::Radio2);
        assert_eq!(target_of(crate::session::TxTarget::Thetis), BufferViewTarget::Thetis);
        // Both positions of an idle chain: a tick that plays or holds audio
        // is noted, an idle one is not, so the view stops between overs.
        assert!(transmitting(true, 0) && transmitting(false, 2));
        assert!(!transmitting(false, 0));
        let step = &sdr_remote_core::source_text::production_code(include_str!("tx_recover.rs"));
        assert_eq!(step.matches("if crate::buffer_view::transmitting(!out.pcm.is_empty(), jitter.depth()) {\n        loss.note_view(jitter, trim, ring);").count(), 1);
        // The network loop takes every interval, also without askers, before
        // it looks who asks; and Thetis's ring is read in samples per ms.
        let network = &sdr_remote_core::source_text::production_code(include_str!("network.rs"));
        assert_eq!(network.matches("let views = buffer_views.take();\n                    let askers = buffer_view_askers.current(Instant::now());\n                    if !askers.is_empty() {").count(), 1);
        assert_eq!(network.matches("crate::buffer_view::THETIS_RING_SAMPLES_PER_MS,").count(), 1);
        // One view, ten times a second, and all three chains note in it: the
        // one the network loop takes.
        assert_eq!(network.matches("BufferViews::default()").count(), 1);
        assert_eq!(network.matches("let mut buffer_view_tick = interval(Duration::from_millis(100));").count(), 1);
        for chain in [
            "crate::tx_recover::TxLoss::new(\"Thetis\").with_view(\n            buffer_views.clone(),\n            crate::buffer_view::target_of(crate::session::TxTarget::Thetis),",
            "radio_tx_task(\"Radio 1\", crate::session::TxTarget::Yaesu1, pkt_rx, tx_audio, yaesu_mic_gain.clone(), timing, tx_rate, released_tx.clone(), buffer_views.clone()));",
            "radio_tx_task(\"Radio 2\", crate::session::TxTarget::Yaesu2, pkt_rx, tx_audio, yaesu2_mic_gain.clone(), timing, tx_rate, released_tx.clone(), buffer_views.clone()));",
        ] {
            assert_eq!(network.matches(chain).count(), 1, "in the network loop: {chain}");
        }
        assert_eq!(THETIS_RING_SAMPLES_PER_MS, 48, "the TCI ring runs at 48 kHz");
    }

    /// The receive buffer: the highest fill of an interval, a fill of zero
    /// sent (an empty buffer is a measure, not a missing one), nothing for an
    /// interval without a note, each target apart; and the receive loop notes
    /// RX1's fill where the feed line measures it, while someone listens, and
    /// the network loop sends it to those that ask for it with their own bit.
    #[test]
    fn a_receive_interval_gives_its_highest_fill() {
        let v = BufferViews::default();
        assert!(v.take_rx().is_empty());
        v.note_rx(BufferViewTarget::Thetis, 25);
        v.note_rx(BufferViewTarget::Thetis, 41);
        v.note_rx(BufferViewTarget::Thetis, 3);
        assert_eq!(v.take_rx(), vec![RxBufferViewPacket { target: BufferViewTarget::Thetis, fill_ms: 41 }]);
        assert!(v.take_rx().is_empty(), "the interval is forgotten");
        v.note_rx(BufferViewTarget::Thetis, 0);
        assert_eq!(v.take_rx(), vec![RxBufferViewPacket { target: BufferViewTarget::Thetis, fill_ms: 0 }]);
        v.note_rx(BufferViewTarget::Radio2, 70);
        assert_eq!(v.take_rx(), vec![RxBufferViewPacket { target: BufferViewTarget::Radio2, fill_ms: 70 }]);
        // The transmit view is not touched by it.
        v.note_rx(BufferViewTarget::Thetis, 9);
        assert!(v.take().is_empty());
        assert_eq!(v.take_rx().len(), 1);
        let loops = &sdr_remote_core::source_text::production_code(include_str!("audio_loops.rs"));
        assert_eq!(loops.matches("let mut out = ThetisTick { fill: listening.then_some(self.rx1.len()), ..ThetisTick::default() };").count(), 1);
        assert_eq!(loops.matches("if let Some(fill) = step.fill {
                    buffer_views.note_rx(sdr_remote_core::protocol::BufferViewTarget::Thetis, fill * 20 / tci_frame_samples);").count(), 1);
        let network = &sdr_remote_core::source_text::production_code(include_str!("network.rs"));
        assert_eq!(network.matches("rx_buffer_view_askers.heartbeat(addr, hb.capabilities.has(Capabilities::RX_BUFFER_VIEW), Instant::now());").count(), 1);
        assert_eq!(network.matches("let rx_views = buffer_views.take_rx();
                    let rx_askers = rx_buffer_view_askers.current(Instant::now());
                    if !rx_askers.is_empty() {").count(), 1);
        assert_eq!(network.matches("audio_stats, server_start, views,").count(), 1, "the receive loop notes in the view the network loop takes");
    }

    /// A take resets every highest value of a slot, also of one it sends
    /// nothing for: a depth that stood without a target (a tick whose stores
    /// land in another order than they were made) is not carried into the
    /// next interval.
    #[test]
    fn a_take_leaves_nothing_of_its_interval_behind() {
        let v = BufferViews::default();
        let s = &v.slots[BufferViewTarget::Radio1.index()];
        s.depth_max.store(9, Ordering::Relaxed);
        s.lead_seen.store(1, Ordering::Relaxed);
        s.lead_max.store(70, Ordering::Relaxed);
        assert!(v.take().is_empty(), "no target, no packet");
        v.note(BufferViewTarget::Radio1, noted(3, 1, Some(5)));
        let p = v.take();
        assert_eq!((p[0].depth_frames, p[0].lead_ms), (1, Some(5)), "the interval before is gone");
    }

    /// A client asks while its view is drawn; it is dropped as soon as it says
    /// no, or two seconds after its last heartbeat with the bit, and taken in
    /// again when it asks again.
    #[test]
    fn a_client_asks_only_while_its_heartbeat_says_so() {
        let mut a = Askers::default();
        let t0 = Instant::now();
        let c: SocketAddr = "127.0.0.1:5000".parse().unwrap();
        a.heartbeat(c, true, t0);
        assert_eq!(a.current(t0), vec![c]);
        assert_eq!(a.current(t0 + ASKED_FOR), vec![c]);
        let later = t0 + ASKED_FOR + Duration::from_millis(1);
        assert!(a.current(later).is_empty(), "gone without a word");
        a.heartbeat(c, true, later);
        assert_eq!(a.current(later), vec![c], "back after it lapsed");
        a.heartbeat(c, false, later);
        assert!(a.current(later).is_empty(), "the view left the screen");
    }
}
