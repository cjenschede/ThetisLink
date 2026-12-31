// SPDX-License-Identifier: GPL-2.0-or-later
//! No antenna is switched while the radio software transmits: what the devices that switch one
//! (Amplitec, RF2K-S) know of the air. A request is judged by the air as its asker read it; the
//! device's own thread looks once more right before it sends, since a command can wait there. What
//! cannot be read counts as transmitting.
//!
//! Port B can also be a Yaesu's (`crate::amplitec_b`): then B is not switched while that radio
//! transmits either - as the radio says, as ThetisLink keyed it, or while its PTT waits for the
//! tuner (`TuneArm::holds`).

use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{OnceLock, Weak};
use std::time::{Duration, Instant};

use crate::amplitec_b::TuneArm;
use crate::ptt::PttController;
use crate::yaesu::YaesuState;

/// One Yaesu slot as port B reads it: the radio's state and the flag ThetisLink keys it by.
pub type BRadio = (Weak<std::sync::Mutex<YaesuState>>, Weak<AtomicBool>);

/// How long the last look waits for the transmitter's state before it counts as not known.
const LOOK_WAIT: Duration = Duration::from_millis(500);

#[derive(Default)]
pub struct AntennaAir {
    /// Something transmits, as the network loop last saw it: for the buttons of the server screen.
    noted: AtomicBool,
    now: OnceLock<Weak<tokio::sync::Mutex<PttController>>>,
    /// The radio on port B, as the setting has it (`amplitec_b_radio`), from the network loop.
    b_radio: AtomicU8,
    /// The two Yaesu slots and the Tune arm, for B.
    b_radios: OnceLock<([Option<BRadio>; 2], Weak<TuneArm>)>,
}

impl AntennaAir {
    pub fn note(&self, on_the_air: bool) {
        self.noted.store(on_the_air, Ordering::Relaxed);
    }

    pub fn noted(&self) -> bool {
        self.noted.load(Ordering::Relaxed)
    }

    /// Where the last look reads. Weak: a device's thread does not keep the link to the radio
    /// software open when this server stops.
    pub fn read_from(&self, ptt: Weak<tokio::sync::Mutex<PttController>>) {
        let _ = self.now.set(ptt);
    }

    /// Which radio hangs on port B now (`amplitec_b_radio`).
    pub fn set_b_radio(&self, b_radio: u8) {
        self.b_radio.store(b_radio, Ordering::Relaxed);
    }

    /// Which radio hangs on port B, as last set.
    pub fn b_radio(&self) -> u8 {
        self.b_radio.load(Ordering::Relaxed)
    }

    /// Where port B's radio is read: the two Yaesu slots (none where no radio is configured) and
    /// the Tune arm.
    pub fn b_radios_from(&self, slots: [Option<BRadio>; 2], arm: Weak<TuneArm>) {
        let _ = self.b_radios.set((slots, arm));
    }

    /// Whether the Yaesu on port B transmits, or may be about to: false when no Yaesu hangs on B
    /// or none is configured in its slot; true when it cannot be read (the server stopped). Its
    /// state is a short lock of its own, never held across anything.
    pub fn yaesu_on_b_on_the_air(&self) -> bool {
        let Some(slot) = crate::amplitec_b::yaesu_slot_on_b(self.b_radio.load(Ordering::Relaxed)) else { return false };
        let Some((slots, arm)) = self.b_radios.get() else { return true };
        let Some((state, flag)) = &slots[slot] else { return false };
        let (Some(state), Some(flag), Some(arm)) = (state.upgrade(), flag.upgrade(), arm.upgrade()) else { return true };
        flag.load(Ordering::Relaxed)
            || arm.holds(crate::amplitec_b::target_of_slot(slot))
            || state.lock().unwrap_or_else(|e| e.into_inner()).on_the_air()
    }

    /// For the buttons of port B on the server screen: the radio software as noted, or the Yaesu
    /// on B.
    pub fn noted_for_b(&self) -> bool {
        self.noted() || self.yaesu_on_b_on_the_air()
    }

    /// The last look before port B moves: as `free_now`, and the Yaesu on B does not transmit.
    pub fn free_now_for_b(&self) -> bool {
        !self.yaesu_on_b_on_the_air() && self.free_now()
    }

    /// The last look, from the device's own thread and with no lock of it held: whether nothing
    /// transmits at this moment. False as well before the network runs, after it stopped, and when
    /// the transmitter's state stays in use for `LOOK_WAIT`.
    pub fn free_now(&self) -> bool {
        let Some(ptt) = self.now.get().and_then(Weak::upgrade) else { return false };
        let from = Instant::now();
        loop {
            if let Ok(p) = ptt.try_lock() {
                return !p.tx_now().on_the_air();
            }
            if from.elapsed() >= LOOK_WAIT {
                return false;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    /// The last look reads the transmitter as it is when it gets to it, and takes what it cannot
    /// read for transmitting: before there is one, after it is gone, and while it stays in use.
    /// Twice with the same one.
    #[test]
    fn what_cannot_be_read_counts_as_transmitting() {
        let air = AntennaAir::default();
        assert!(!air.free_now(), "nothing to read yet");
        let ptt = Arc::new(tokio::sync::Mutex::new(PttController::new_tci(None, None)));
        air.read_from(Arc::downgrade(&ptt));
        for _ in 0..2 {
            assert!(air.free_now());
            ptt.blocking_lock().transmit_for_test(true);
            assert!(!air.free_now());
            ptt.blocking_lock().transmit_for_test(false);
            // In use, and transmitting by the time it is let go.
            let mut held = ptt.blocking_lock();
            std::thread::scope(|s| {
                let look = s.spawn(|| air.free_now());
                std::thread::sleep(Duration::from_millis(50));
                held.transmit_for_test(true);
                drop(held);
                assert!(!look.join().unwrap(), "as it is after the wait");
            });
            // In use for a moment, and receiving by the time it is let go.
            let mut held = ptt.blocking_lock();
            std::thread::scope(|s| {
                let look = s.spawn(|| air.free_now());
                std::thread::sleep(Duration::from_millis(50));
                held.transmit_for_test(false);
                drop(held);
                assert!(look.join().unwrap(), "a moment in use is waited for");
            });
            let held = ptt.blocking_lock();
            let from = Instant::now();
            assert!(!air.free_now(), "in use too long");
            assert!(from.elapsed() >= LOOK_WAIT);
            drop(held);
        }
        assert_eq!(Arc::strong_count(&ptt), 1, "the look keeps nothing alive");
        drop(ptt);
        assert!(!air.free_now(), "the server stopped");
    }

    /// Port B reads the Yaesu that hangs on it, and only that one: its flag, its own word, its
    /// wait for the tuner. RX2 on B, or no radio in the slot: nothing of a Yaesu counts. Twice,
    /// and for both slots.
    #[test]
    fn port_b_reads_the_yaesu_on_it() {
        let air = AntennaAir::default();
        let ptt = Arc::new(tokio::sync::Mutex::new(PttController::new_tci(None, None)));
        air.read_from(Arc::downgrade(&ptt));
        air.set_b_radio(1);
        assert!(air.yaesu_on_b_on_the_air(), "not wired yet: counts as transmitting");
        let states = [Arc::new(std::sync::Mutex::new(YaesuState::default())), Arc::new(std::sync::Mutex::new(YaesuState::default()))];
        let flags = [Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false))];
        let arm = Arc::new(TuneArm::default());
        air.b_radios_from(
            [Some((Arc::downgrade(&states[0]), Arc::downgrade(&flags[0]))), Some((Arc::downgrade(&states[1]), Arc::downgrade(&flags[1])))],
            Arc::downgrade(&arm),
        );
        for _ in 0..2 {
            for slot in 0..2usize {
                let other = 1 - slot;
                air.set_b_radio(slot as u8 + 1);
                assert!(air.free_now_for_b() && !air.noted_for_b(), "slot {slot}: quiet");
                flags[slot].store(true, Ordering::Relaxed);
                assert!(!air.free_now_for_b() && air.noted_for_b(), "slot {slot}: keyed by ThetisLink");
                flags[slot].store(false, Ordering::Relaxed);
                states[slot].lock().unwrap().tx_active = true;
                assert!(!air.free_now_for_b(), "slot {slot}: the radio says it transmits");
                states[slot].lock().unwrap().tx_active = false;
                let t = std::time::Instant::now();
                let by = std::net::SocketAddr::from(([127, 0, 0, 1], 1));
                arm.press(Some(by), t, true);
                arm.radio_claim(crate::amplitec_b::target_of_slot(slot), by, t, true, crate::amplitec_b::TuneSeen::default());
                assert!(!air.free_now_for_b(), "slot {slot}: its PTT waits for the tuner");
                arm.cancel();
                flags[other].store(true, Ordering::Relaxed);
                states[other].lock().unwrap().tx_active = true;
                assert!(air.free_now_for_b(), "slot {slot}: the other radio is not on B");
                air.set_b_radio(0);
                assert!(air.free_now_for_b(), "RX2 on B: no Yaesu counts");
                flags[other].store(false, Ordering::Relaxed);
                states[other].lock().unwrap().tx_active = false;
            }
            air.set_b_radio(1);
            ptt.blocking_lock().transmit_for_test(true);
            assert!(!air.free_now_for_b() && !air.free_now(), "the radio software transmits: B waits too");
            ptt.blocking_lock().transmit_for_test(false);
        }
        let lone = AntennaAir::default();
        lone.read_from(Arc::downgrade(&ptt));
        lone.b_radios_from([None, None], Arc::downgrade(&arm));
        lone.set_b_radio(2);
        assert!(lone.free_now_for_b(), "no radio in the slot: nothing to transmit");
        drop(states);
        air.set_b_radio(1);
        assert!(air.yaesu_on_b_on_the_air(), "gone: counts as transmitting");
    }
}
