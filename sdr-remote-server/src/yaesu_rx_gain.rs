// SPDX-License-Identifier: GPL-2.0-or-later
//! The receive gain of both Yaesu radios on this server (build 18): what the
//! settings say, the model each radio turned out to be, and the level button's
//! measurement. Shared by the radio's audio loop (which applies it, atomics
//! only), the presence task (which knows the model) and the server screen
//! (which sets it and saves it). The arithmetic is in
//! `sdr_remote_core::yaesu_rx_gain`.

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU8, Ordering};
use std::sync::Mutex;
use std::time::Instant;

use sdr_remote_core::yaesu_rx_gain::{self as gain, Levelled, Leveller};

/// No gain set in the settings: the model's default.
const NOT_SET: u32 = u32::MAX;

#[derive(Default)]
struct Slot {
    /// The gain in dB as f32 bits, `NOT_SET` for the model's default.
    set_db: AtomicU32,
    model: AtomicU8,
    /// The level button was pressed and the loop is listening.
    levelling: AtomicBool,
    leveller: Mutex<Leveller>,
    /// The level button's finding, until the screen has taken it.
    levelled: Mutex<Option<Levelled>>,
    /// When the level button was pressed while it listens, and when it found
    /// something once it has: it gives up after `LEVEL_TIMEOUT`, and what it
    /// found is dropped after `LEVEL_TIMEOUT` too, so a screen that comes back
    /// an hour later does not set a gain measured on the band of an hour ago.
    started: Mutex<Option<Instant>>,
}

/// Both radios' receive gain.
pub struct RxGains {
    slots: [Slot; 2],
    /// The settings' "levels tuned" box: which table the defaults come from.
    tuned: AtomicBool,
}

impl Default for RxGains {
    fn default() -> Self {
        let g = RxGains { slots: Default::default(), tuned: AtomicBool::new(false) };
        for s in &g.slots {
            s.set_db.store(NOT_SET, Ordering::Relaxed);
        }
        g
    }
}

impl RxGains {
    /// From the settings, at the server's start; said per radio, so a field log
    /// has the gain that stood.
    pub fn load(&self, config: &crate::config::ServerConfig) {
        self.tuned.store(config.yaesu_rx_levels_tuned, Ordering::Relaxed);
        self.set(0, config.yaesu_rx_gain_db);
        self.set(1, config.yaesu2_rx_gain_db);
        for (slot, db) in [config.yaesu_rx_gain_db, config.yaesu2_rx_gain_db].into_iter().enumerate() {
            match db {
                Some(d) => log::info!("Yaesu {} receive gain: {:+.1} dB (set)", slot + 1, gain::clamp_db(d)),
                None => log::info!(
                    "Yaesu {} receive gain: the model's default ({} levels)",
                    slot + 1,
                    if config.yaesu_rx_levels_tuned { "tuned" } else { "factory" }
                ),
            }
        }
    }

    /// A gain from the screen (or `None`: the model's default). Atomics only.
    pub fn set(&self, slot: usize, db: Option<f32>) {
        let bits = db.map_or(NOT_SET, |d| gain::clamp_db(d).to_bits());
        self.slots[slot].set_db.store(bits, Ordering::Relaxed);
    }

    /// The model the radio turned out to be, from the presence task.
    pub fn set_model(&self, slot: usize, model: u8) {
        self.slots[slot].model.store(model, Ordering::Relaxed);
    }

    /// The gain in dB a radio gets now, and whether it is the model's default.
    pub fn db(&self, slot: usize) -> (f32, bool) {
        let s = &self.slots[slot];
        match s.set_db.load(Ordering::Relaxed) {
            NOT_SET => (gain::default_db(s.model.load(Ordering::Relaxed), self.tuned.load(Ordering::Relaxed)), true),
            bits => (f32::from_bits(bits), false),
        }
    }

    /// The level button: listen to what the radio delivers for a while.
    pub fn start_levelling(&self, slot: usize) {
        let s = &self.slots[slot];
        *s.leveller.lock().expect("leveller") = Leveller::default();
        *s.levelled.lock().expect("levelled") = None;
        *s.started.lock().expect("started") = Some(Instant::now());
        s.levelling.store(true, Ordering::Release);
    }

    /// The slider or "Default" while the button listens: the measurement is
    /// dropped, also one that just finished and has not been taken, so it does
    /// not overwrite what was just chosen.
    pub fn stop_levelling(&self, slot: usize) {
        let s = &self.slots[slot];
        s.levelling.store(false, Ordering::Release);
        *s.started.lock().expect("started") = None;
        *s.leveller.lock().expect("leveller") = Leveller::default();
        *s.levelled.lock().expect("levelled") = None;
    }

    /// From the screen while the button listens: after `LEVEL_TIMEOUT` without
    /// enough audio it gives up and says so (nobody listened to the radio).
    pub fn check_levelling(&self, slot: usize, now: Instant) {
        let s = &self.slots[slot];
        if !s.levelling.load(Ordering::Acquire) {
            return;
        }
        let late = s.started.lock().expect("started").is_some_and(|t| now.saturating_duration_since(t) >= gain::LEVEL_TIMEOUT);
        if late {
            s.levelling.store(false, Ordering::Release);
            *s.levelled.lock().expect("levelled") = Some(Levelled::NoAudio);
            *s.started.lock().expect("started") = Some(now);
        }
    }

    pub fn is_levelling(&self, slot: usize) -> bool {
        self.slots[slot].levelling.load(Ordering::Acquire)
    }

    /// The level button's finding, once, for the screen to show and save.
    /// Taken, not read: said and saved once. A finding older than
    /// `LEVEL_TIMEOUT` is dropped instead.
    pub fn take_levelled(&self, slot: usize, now: Instant) -> Option<Levelled> {
        let s = &self.slots[slot];
        let found = s.levelled.lock().expect("levelled").take()?;
        let fresh = s.started.lock().expect("started").map_or(true, |t| now.saturating_duration_since(t) < gain::LEVEL_TIMEOUT);
        fresh.then_some(found)
    }

    /// In the radio's audio loop, for every frame: the level button hears the
    /// frame before the gain, then the gain is applied. No lock unless the
    /// level button is listening. The button only measures: what it found is
    /// set and saved by the screen when it takes it (`take_levelled`), so a gain
    /// never changes without the row saying so. A measurement older than
    /// `LEVEL_TIMEOUT` is not finished here (a listener that came back minutes
    /// later would finish it with audio of another moment).
    pub fn receive(&self, slot: usize, frame: &mut [f32]) {
        let s = &self.slots[slot];
        if s.levelling.load(Ordering::Acquire) {
            // A cleared start is a stop on its way, not a measurement too late.
            let late = s.started.lock().expect("started").is_some_and(|t| t.elapsed() >= gain::LEVEL_TIMEOUT);
            if late {
                s.levelling.store(false, Ordering::Release);
                *s.levelled.lock().expect("levelled") = Some(Levelled::NoAudio);
                *s.started.lock().expect("started") = Some(Instant::now());
            } else {
                let mut l = s.leveller.lock().expect("leveller");
                if l.feed(frame) {
                    *s.levelled.lock().expect("levelled") = Some(l.result());
                    // From now on the moment it was found: see `take_levelled`.
                    *s.started.lock().expect("started") = Some(Instant::now());
                    s.levelling.store(false, Ordering::Release);
                }
            }
        }
        let f = gain::factor(self.db(slot).0);
        if f != 1.0 {
            gain::apply(frame, f);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Not set: the model's default, from the table the settings choose; set:
    /// that, in range; the level button sets the gain for the frames after it
    /// and says what it found once; the audio loop applies it, and the presence
    /// task and the loop use this one value.
    #[test]
    fn a_radio_gets_its_gain() {
        let g = RxGains::default();
        assert_eq!(g.db(0), (10.0, true), "a 991A, factory");
        g.set_model(1, 1);
        assert_eq!(g.db(1), (24.5, true), "an FTX-1, factory");
        g.tuned.store(true, Ordering::Relaxed);
        assert_eq!(g.db(1), (2.0, true), "tuned");
        g.set(1, Some(13.3));
        assert_eq!(g.db(1), (13.5, false), "set, on its step");
        g.set(1, None);
        assert_eq!(g.db(1).1, true, "back to the default");
        let mut f = [0.1f32; 4];
        g.set(0, Some(6.0));
        g.receive(0, &mut f);
        assert!((f[0] - 0.1995).abs() < 0.001, "+6 dB applied: {}", f[0]);

        g.set(0, Some(0.0));
        g.start_levelling(0);
        assert!(g.is_levelling(0));
        let peak = 10f32.powf(-27.0 / 20.0);
        for _ in 0..gain::LEVEL_FRAMES {
            let mut frame = [peak, 0.0];
            g.receive(0, &mut frame);
        }
        assert!(!g.is_levelling(0), "done after three seconds");
        assert_eq!(g.db(0), (0.0, false), "the button only measures: nothing set until the screen takes it");
        let found = g.take_levelled(0, Instant::now());
        assert!(matches!(found, Some(Levelled::Gain { db, .. }) if db == 17.0));
        assert_eq!(g.take_levelled(0, Instant::now()), None, "said once");
        // What the screen does with it.
        g.set(0, Some(17.0));
        let mut frame = [peak];
        g.receive(0, &mut frame);
        assert!((20.0 * frame[0].log10() + 10.0).abs() < 0.1, "the next frame at the target");

        // The button without a listener gives up after the timeout and says so;
        // the slider while it listens stops it.
        g.start_levelling(1);
        let t = Instant::now();
        g.check_levelling(1, t);
        assert!(g.is_levelling(1), "not yet");
        g.check_levelling(1, t + gain::LEVEL_TIMEOUT);
        assert!(!g.is_levelling(1));
        // Taken on the same clock: the finding is stamped when it was found.
        assert_eq!(g.take_levelled(1, t + gain::LEVEL_TIMEOUT + std::time::Duration::from_millis(1)), Some(Levelled::NoAudio));
        // A stop on its way (started cleared, levelling not yet) is not "too late".
        g.start_levelling(1);
        *g.slots[1].started.lock().unwrap() = None;
        g.receive(1, &mut [0.5]);
        assert_ne!(g.take_levelled(1, Instant::now()), Some(Levelled::NoAudio), "no false 'no audio'");
        g.stop_levelling(1);
        g.start_levelling(1);
        g.stop_levelling(1);
        let before = g.db(1);
        for _ in 0..gain::LEVEL_FRAMES {
            g.receive(1, &mut [0.5]);
        }
        assert_eq!((g.db(1), g.take_levelled(1, Instant::now())), (before, None), "a stopped measurement sets nothing");
        // One that finished just before the slider stopped it is not taken either.
        g.start_levelling(1);
        for _ in 0..gain::LEVEL_FRAMES {
            g.receive(1, &mut [0.5]);
        }
        g.stop_levelling(1);
        assert_eq!(g.take_levelled(1, Instant::now()), None, "a finished measurement the slider overrode");
        // One that ran past its time is not finished by a later listener.
        g.start_levelling(1);
        *g.slots[1].started.lock().unwrap() = Some(Instant::now() - gain::LEVEL_TIMEOUT);
        g.receive(1, &mut [0.5]);
        assert!(!g.is_levelling(1));
        assert_eq!(g.take_levelled(1, Instant::now()), Some(Levelled::NoAudio), "too late: no audio, nothing measured");
        // A finding the screen comes back to after the timeout is dropped: the
        // band and the station of then are not those of now.
        g.start_levelling(1);
        for _ in 0..gain::LEVEL_FRAMES {
            g.receive(1, &mut [0.1]);
        }
        let found_at = Instant::now();
        assert_eq!(g.take_levelled(1, found_at + gain::LEVEL_TIMEOUT), None, "an old finding is not set");
        g.start_levelling(1);
        for _ in 0..gain::LEVEL_FRAMES {
            g.receive(1, &mut [0.1]);
        }
        assert!(matches!(g.take_levelled(1, Instant::now()), Some(Levelled::Gain { .. })), "a fresh one is");

        // The settings: each radio its own value, the tuned box chooses the table.
        let mut c = crate::config::ServerConfig::default();
        c.yaesu_rx_levels_tuned = true;
        c.yaesu_rx_gain_db = None;
        c.yaesu2_rx_gain_db = Some(-3.0);
        let l = RxGains::default();
        l.set_model(0, 1);
        l.load(&c);
        assert_eq!((l.db(0), l.db(1)), ((2.0, true), (-3.0, false)), "radio 1 the tuned FTX-1 default, radio 2 its own");

        let loops = &sdr_remote_core::source_text::production_code(include_str!("audio_loops.rs"));
        // First thing after the frame is taken: before the squelch and the TX mute.
        assert_eq!(loops.matches("RadioTick::Starved => continue,\n                };\n                // The receive gain, first: the level button hears what the\n                // radio delivers, the squelch and the encoders what the clients\n                // will hear. Atomics only.\n                rx_gains.receive(slot as usize, &mut frame);").count(), 1, "the radio's loop applies it, first");
        let network = &sdr_remote_core::source_text::production_code(include_str!("network.rs"));
        assert_eq!(network.matches("rx_gains.set_model(0, model0);\n                                rx_gains.set_model(1, model1);").count(), 1, "the presence task tells the model");
        assert_eq!(network.matches("rx_gain_on_server: true,").count(), 1, "and says the server applies it");
        assert_eq!(network.matches("rx_levels_tuned: true,").count(), 1, "and tells an older client to use the small correction");
        // The name the server last saw goes to the clients too.
        assert_eq!(network.matches("if self.tci_probe.hpsdr_rs.load(std::sync::atomic::Ordering::Relaxed) {
                                state_flags = state_flags
                                    .with(sdr_remote_core::protocol::ServerStateFlags::RADIO_NAMED_HPSDR_RS);").count(), 1);
        // The panel's name for the radio software, kept while the link is down.
        assert_eq!(network.matches("let up = p.tci_connected();
                                if up {
                                    probe.hpsdr_rs.store(p.tci.sdr_identity.is_hpsdr_rs(), std::sync::atomic::Ordering::Relaxed);").count(), 1);
    }
}
