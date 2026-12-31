// SPDX-License-Identifier: GPL-2.0-or-later
//! The fields a front-end does not take from the server for a while after it changed them itself,
//! besides the TCI window's (`tci_window`): the frequency, the mode, the filter edges of RX1 and RX2
//! and each Yaesu's mode, levels, switches, RF gain, squelch and power. Each with its own rule, one
//! function per rule; the desktop calls them for its own fields, the app keeps the fields in
//! [`PanelHeld`].
//!
//! A new session ends every hold at once: what was set in the last one may never have reached the
//! radio, so the server's values are taken again.

use std::time::{Duration, Instant};

use sdr_remote_core::protocol::ControlId;

use crate::commands::Command;
use crate::panel_step::YAESU_ACCEPT_AFTER;
use crate::state::RadioState;
use crate::tci_window::TciWindowed;

/// As `TCI_ACCEPT_AFTER` for RX1's and RX2's mode, on the same stamp: the mode follows the server
/// sooner. The engine sets the mode itself when it sends one, and the server's echoes of the steps
/// before come after it: within this, neither is taken. It can be no longer than
/// `TCI_ACCEPT_AFTER`, for only the controls block clears the stamp; a longer one would end there
/// unseen.
pub const MODE_ACCEPT_AFTER: Duration = Duration::from_millis(500);

/// A frequency sent from here is shown until the server says it, or for at most this long.
const FREQ_HOLD_MAX: Duration = Duration::from_millis(1000);

/// A frequency sent from here is shown at least this long, even when the server says it at once.
const FREQ_HOLD_LEAST: Duration = Duration::from_millis(200);

/// A Yaesu frequency sent from here is shown at least this long, and at most this long while the
/// radio says another. Shorter than RX1's: the engine takes a Yaesu frequency only when the radio
/// says it, so there is no echo of an older step to wait out.
const YAESU_FREQ_HOLD_LEAST: Duration = Duration::from_millis(120);
const YAESU_FREQ_HOLD_MAX: Duration = Duration::from_millis(1000);

/// A Yaesu's power sent from here is shown until the radio reads it back, or for at most this long:
/// the radio's readback is slow and would move the value back and forth.
const YAESU_POWER_HOLD_MAX: Duration = Duration::from_millis(3000);

/// Whether a Yaesu's power `sent` from here at `sent_at` (`None`: no moment known) ends now: the
/// radio reads it back, or it is `YAESU_POWER_HOLD_MAX` old. The desktop's rule for its Yaesu
/// fields and the app's for its panels.
pub fn yaesu_power_pending_ends(sent: u16, sent_at: Option<Instant>, radio: u16, now: Instant) -> bool {
    radio == sent || sent_at.map_or(true, |at| now.saturating_duration_since(at) >= YAESU_POWER_HOLD_MAX)
}

/// Whether the server's mode is taken now, with the TCI window's stamp `tci_changed_at`.
pub fn mode_accepts(tci_changed_at: Option<Instant>, now: Instant) -> bool {
    tci_changed_at.map_or(true, |t| now.saturating_duration_since(t) > MODE_ACCEPT_AFTER)
}

/// Whether a frequency sent from here at `sent_at` (`None`: no moment known) ends now: at least
/// `FREQ_HOLD_LEAST` old, and the server says it or it is older than `FREQ_HOLD_MAX`.
pub fn pending_freq_ends(sent_hz: u64, sent_at: Option<Instant>, server_hz: u64, now: Instant) -> bool {
    let Some(at) = sent_at else { return true };
    let age = now.saturating_duration_since(at);
    age >= FREQ_HOLD_LEAST && (server_hz == sent_hz || age > FREQ_HOLD_MAX)
}

/// Whether a Yaesu frequency sent from here at `sent_at` (`None`: no moment known) ends now: at
/// least `YAESU_FREQ_HOLD_LEAST` old, and the radio says it or it is older than
/// `YAESU_FREQ_HOLD_MAX`. The desktop's rule for its Yaesu fields and the app's for its panels.
pub fn yaesu_pending_freq_ends(sent_hz: u64, sent_at: Option<Instant>, radio_hz: u64, now: Instant) -> bool {
    let Some(at) = sent_at else { return true };
    let age = now.saturating_duration_since(at);
    age >= YAESU_FREQ_HOLD_LEAST && (radio_hz == sent_hz || age > YAESU_FREQ_HOLD_MAX)
}

/// What a new session keeps of a stamp of a change made here: one made since the session began
/// (`started`, sent before the front-end saw the new session) belongs to it and stays; an older
/// one goes.
pub fn kept_in_new_session(stamp: Option<Instant>, started: Option<Instant>) -> Option<Instant> {
    stamp.filter(|t| started.is_some_and(|s| *t >= s))
}

/// Whether a Yaesu's values are taken from the server now, with the moment one was set here.
pub fn yaesu_accepts(changed_at: Option<Instant>, now: Instant) -> bool {
    changed_at.map_or(true, |t| now.saturating_duration_since(t) > YAESU_ACCEPT_AFTER)
}

/// The radio (0 or 1) whose hold a control opens, for the Yaesu controls sent as a control.
pub fn yaesu_slot_of(id: ControlId) -> Option<u8> {
    match id {
        ControlId::YaesuSquelch | ControlId::YaesuRfGain | ControlId::YaesuRfPower => Some(0),
        ControlId::Yaesu2Squelch | ControlId::Yaesu2RfGain | ControlId::Yaesu2RfPower => Some(1),
        _ => None,
    }
}

/// Whether a control sets the filter edges of RX1, which then hold off the server's for a while.
pub fn is_filter_edge(id: ControlId) -> bool {
    matches!(id, ControlId::FilterLow | ControlId::FilterHigh)
}

/// The same for RX2.
pub fn is_rx2_filter_edge(id: ControlId) -> bool {
    matches!(id, ControlId::Rx2FilterLow | ControlId::Rx2FilterHigh)
}

/// The Yaesu (0 or 1) whose power a control sets.
fn yaesu_power_slot(id: ControlId) -> Option<usize> {
    match id {
        ControlId::YaesuRfPower => Some(0),
        ControlId::Yaesu2RfPower => Some(1),
        _ => None,
    }
}

/// One Yaesu's fields with a rule: the mode and the levels taken once its hold is over, the switches,
/// RF gain and squelch also only while it is connected, and taking those ends the hold. The power
/// as well, and while one sent from here waits, only once the radio reads it back
/// (`yaesu_power_pending_ends`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct YaesuHeld {
    pub mode: u8,
    pub feature_levels: [u8; 16],
    pub feature_toggles: u32,
    pub rf_gain: u16,
    pub squelch: u16,
    pub rf_power: u16,
    /// A power sent from here and when.
    pub power_pending: Option<(u16, Instant)>,
    /// When a value of this radio was last set from here.
    pub changed_at: Option<Instant>,
}

/// What the server says of one Yaesu, the fields of [`YaesuHeld`] and whether it is connected.
#[derive(Clone, Copy, Debug)]
pub struct YaesuSaid {
    pub connected: bool,
    pub mode: u8,
    pub feature_levels: [u8; 16],
    pub feature_toggles: u32,
    pub rf_gain: u8,
    pub squelch: u8,
    pub tx_power: u8,
}

impl YaesuSaid {
    /// Radio `slot` (0 or 1) as the state has it.
    pub fn of(s: &RadioState, slot: u8) -> Self {
        if slot == 1 {
            Self {
                connected: s.yaesu2_connected,
                mode: s.yaesu2_mode,
                feature_levels: s.yaesu2_feature_levels,
                feature_toggles: s.yaesu2_feature_toggles,
                rf_gain: s.yaesu2_rf_gain,
                squelch: s.yaesu2_squelch,
                tx_power: s.yaesu2_tx_power,
            }
        } else {
            Self {
                connected: s.yaesu_connected,
                mode: s.yaesu_mode,
                feature_levels: s.yaesu_feature_levels,
                feature_toggles: s.yaesu_feature_toggles,
                rf_gain: s.yaesu_rf_gain,
                squelch: s.yaesu_squelch,
                tx_power: s.yaesu_tx_power,
            }
        }
    }
}

impl YaesuHeld {
    /// Take what the rule allows of what the server says.
    pub fn follow(&mut self, said: &YaesuSaid, now: Instant) {
        if !yaesu_accepts(self.changed_at, now) {
            return;
        }
        self.mode = said.mode;
        self.feature_levels = said.feature_levels;
        if said.connected {
            self.changed_at = None;
            self.feature_toggles = said.feature_toggles;
            self.rf_gain = u16::from(said.rf_gain);
            self.squelch = u16::from(said.squelch);
            let radio = u16::from(said.tx_power);
            if self.power_pending.is_some_and(|(sent, at)| yaesu_power_pending_ends(sent, Some(at), radio, now)) {
                self.power_pending = None;
            }
            if self.power_pending.is_none() {
                self.rf_power = radio;
            }
        }
    }
}

/// The fields with a rule of their own, for a front-end that has no fields of its own for them
/// (the app): the TCI window's, the frequency, the mode, the filter edges and both Yaesus'.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PanelHeld {
    pub tci: TciWindowed,
    pub frequency_hz: u64,
    /// A frequency sent from here and when; shown until it ends (`pending_freq_ends`).
    pub pending_freq: Option<(u64, Instant)>,
    pub mode: u8,
    pub filter_low_hz: i32,
    pub filter_high_hz: i32,
    /// When a filter edge was last set from here; a mode change ends it.
    pub filter_changed_at: Option<Instant>,
    /// RX2's frequency, and one sent from here and when, as RX1's.
    pub rx2_frequency_hz: u64,
    pub rx2_pending_freq: Option<(u64, Instant)>,
    /// The same for RX2, whose mode the server's change ends it with.
    pub rx2_filter_low_hz: i32,
    pub rx2_filter_high_hz: i32,
    pub rx2_filter_changed_at: Option<Instant>,
    rx2_mode: u8,
    pub yaesu: [YaesuHeld; 2],
    /// Each Yaesu's frequency, and one sent from here and when; shown until it ends
    /// (`yaesu_pending_freq_ends`).
    pub yaesu_freq_hz: [u64; 2],
    pub yaesu_pending_freq: [Option<(u64, Instant)>; 2],
    /// The session the fields were last taken in.
    session: Option<u64>,
}

impl PanelHeld {
    /// Take from the server's state what every rule allows now. A new session first ends every hold.
    pub fn follow(&mut self, s: &RadioState, now: Instant) {
        if self.session.replace(s.session_generation) != Some(s.session_generation) {
            self.new_session(s.session_started_at);
        }
        if let Some((hz, at)) = self.pending_freq {
            if pending_freq_ends(hz, Some(at), s.frequency_hz, now) {
                self.pending_freq = None;
            }
        }
        if self.pending_freq.is_none() {
            self.frequency_hz = s.frequency_hz;
        }
        if let Some((hz, at)) = self.rx2_pending_freq {
            if pending_freq_ends(hz, Some(at), s.frequency_rx2_hz, now) {
                self.rx2_pending_freq = None;
            }
        }
        if self.rx2_pending_freq.is_none() {
            self.rx2_frequency_hz = s.frequency_rx2_hz;
        }
        if mode_accepts(self.tci.changed_at, now) && s.mode != self.mode {
            self.filter_changed_at = None;
            self.mode = s.mode;
        }
        if crate::filter_width::accept_server_filter(self.filter_changed_at, now) {
            self.filter_changed_at = None;
            self.filter_low_hz = s.filter_low_hz;
            self.filter_high_hz = s.filter_high_hz;
        }
        // As the desktop's RX2: a mode change the TCI window takes (on RX1's window) takes the
        // filter at once, an edge 0..0 is none yet.
        if mode_accepts(self.tci.changed_at, now) && s.mode_rx2 != self.rx2_mode {
            self.rx2_filter_changed_at = None;
            self.rx2_mode = s.mode_rx2;
        }
        if (s.filter_rx2_low_hz != 0 || s.filter_rx2_high_hz != 0)
            && crate::filter_width::accept_server_filter(self.rx2_filter_changed_at, now)
        {
            self.rx2_filter_changed_at = None;
            self.rx2_filter_low_hz = s.filter_rx2_low_hz;
            self.rx2_filter_high_hz = s.filter_rx2_high_hz;
        }
        self.tci.follow(s, now);
        for slot in 0..2u8 {
            self.yaesu[slot as usize].follow(&YaesuSaid::of(s, slot), now);
        }
        for (slot, radio_hz) in [s.yaesu_freq_a, s.yaesu2_freq_a].into_iter().enumerate() {
            if let Some((hz, at)) = self.yaesu_pending_freq[slot] {
                if yaesu_pending_freq_ends(hz, Some(at), radio_hz, now) {
                    self.yaesu_pending_freq[slot] = None;
                }
            }
            if self.yaesu_pending_freq[slot].is_none() {
                self.yaesu_freq_hz[slot] = radio_hz;
            }
        }
    }

    /// Every hold ends: the server's values are taken at once.
    pub fn new_session(&mut self, started: Option<Instant>) {
        self.tci.changed_at = kept_in_new_session(self.tci.changed_at, started);
        self.pending_freq = self.pending_freq.filter(|(_, at)| kept_in_new_session(Some(*at), started).is_some());
        self.rx2_pending_freq = self.rx2_pending_freq.filter(|(_, at)| kept_in_new_session(Some(*at), started).is_some());
        self.filter_changed_at = kept_in_new_session(self.filter_changed_at, started);
        self.rx2_filter_changed_at = kept_in_new_session(self.rx2_filter_changed_at, started);
        for y in &mut self.yaesu {
            y.changed_at = kept_in_new_session(y.changed_at, started);
            y.power_pending = y.power_pending.filter(|(_, at)| kept_in_new_session(Some(*at), started).is_some());
        }
        for pending in &mut self.yaesu_pending_freq {
            *pending = pending.filter(|(_, at)| kept_in_new_session(Some(*at), started).is_some());
        }
    }

    /// A control was sent from here at `now`: the TCI window, a filter's or a Yaesu's hold opens
    /// for the controls of each.
    pub fn control_sent(&mut self, id: ControlId, now: Instant) {
        self.tci.sent(id, now);
        if is_filter_edge(id) {
            self.filter_changed_at = Some(now);
        }
        if is_rx2_filter_edge(id) {
            self.rx2_filter_changed_at = Some(now);
        }
        if let Some(slot) = yaesu_slot_of(id) {
            self.yaesu[slot as usize].changed_at = Some(now);
        }
    }

    /// A control with its value: as `control_sent`, a filter edge shown at once as it was sent, and
    /// a Yaesu's power shown at once and waiting for the radio to read it back.
    pub fn control_value_sent(&mut self, id: ControlId, value: u16, now: Instant) {
        self.control_sent(id, now);
        let edge = i32::from(value as i16);
        match id {
            ControlId::FilterLow => self.filter_low_hz = edge,
            ControlId::FilterHigh => self.filter_high_hz = edge,
            ControlId::Rx2FilterLow => self.rx2_filter_low_hz = edge,
            ControlId::Rx2FilterHigh => self.rx2_filter_high_hz = edge,
            _ => {}
        }
        if let Some(slot) = yaesu_power_slot(id) {
            let y = &mut self.yaesu[slot];
            y.rf_power = value;
            y.power_pending = Some((value, now));
        }
    }

    /// RX1's mode was sent from here: shown at once, the server's held off for `MODE_ACCEPT_AFTER`
    /// on the TCI window's stamp, and the new mode's filter edges taken again.
    pub fn mode_sent(&mut self, mode: u8, now: Instant) {
        self.mode = mode;
        self.filter_changed_at = None;
        self.tci.changed_at = Some(now);
    }

    /// RX2's frequency was sent from here: held as RX1's (`pending_freq_ends`).
    pub fn rx2_frequency_sent(&mut self, hz: u64, now: Instant) {
        self.rx2_frequency_hz = hz;
        self.rx2_pending_freq = Some((hz, now));
    }

    /// RX2's mode was sent from here: taken at once, the server's mode held off for
    /// `MODE_ACCEPT_AFTER` on the TCI window (so an old echo does not end the filter hold set after
    /// it), and the new mode's filter edges taken again, as RX1's (`mode_sent`) and the desktop's
    /// (`mode_taken_here`).
    pub fn rx2_mode_sent(&mut self, mode: u8, now: Instant) {
        self.rx2_mode = mode;
        self.rx2_filter_changed_at = None;
        self.tci.changed_at = Some(now);
    }

    /// RX1's frequency was sent from here.
    pub fn frequency_sent(&mut self, hz: u64, now: Instant) {
        self.frequency_hz = hz;
        self.pending_freq = Some((hz, now));
    }

    /// A typed control of Yaesu `slot` (0 or 1) was sent from here: its hold opens, and a switch or
    /// a level shows the value sent at once (`YaesuCtrlKind`), as the desktop's buttons do.
    pub fn yaesu_control_sent(&mut self, slot: u8, control: u8, value: u16, now: Instant) {
        self.yaesu_sent(slot, now);
        let Some(y) = self.yaesu.get_mut(slot as usize) else { return };
        match sdr_remote_core::protocol::YaesuCtrlKind::of(control) {
            sdr_remote_core::protocol::YaesuCtrlKind::Switch(bit) => {
                let mask = 1u32 << bit;
                y.feature_toggles = if value != 0 { y.feature_toggles | mask } else { y.feature_toggles & !mask };
            }
            sdr_remote_core::protocol::YaesuCtrlKind::Level(index) => {
                if let Some(level) = y.feature_levels.get_mut(index as usize) {
                    *level = value.min(255) as u8;
                }
            }
            sdr_remote_core::protocol::YaesuCtrlKind::Other => {}
        }
    }

    /// Yaesu `slot`'s (0 or 1) frequency was sent from here.
    pub fn yaesu_frequency_sent(&mut self, slot: u8, hz: u64, now: Instant) {
        if let Some(pending) = self.yaesu_pending_freq.get_mut(slot as usize) {
            self.yaesu_freq_hz[slot as usize] = hz;
            *pending = Some((hz, now));
        }
    }

    /// A value of Yaesu `slot` (0 or 1) was set from here, not as a control (its mode, a switch or
    /// a level).
    pub fn yaesu_sent(&mut self, slot: u8, now: Instant) {
        if let Some(y) = self.yaesu.get_mut(slot as usize) {
            y.changed_at = Some(now);
        }
    }

    /// What a command sent from the app opens of the holds: one place for its screens and its
    /// panels, so a value a panel set holds as long as the same value set on a screen.
    pub fn command_sent(&mut self, command: &Command, now: Instant) {
        match *command {
            Command::SetFrequency(hz) => self.frequency_sent(hz, now),
            Command::SetFrequencyRx2(hz) => self.rx2_frequency_sent(hz, now),
            Command::SetMode(mode) => self.mode_sent(mode, now),
            Command::SetModeRx2(mode) => self.rx2_mode_sent(mode, now),
            Command::SetControl(id, value) => self.control_value_sent(id, value, now),
            Command::SetYaesuMode(_) => self.yaesu_sent(0, now),
            Command::SetYaesu2Mode(_) => self.yaesu_sent(1, now),
            Command::SetYaesuControl(slot, control, value) => self.yaesu_control_sent(slot, control, value, now),
            Command::SetYaesuFreq(hz) => self.yaesu_frequency_sent(0, hz, now),
            Command::SetYaesu2Freq(hz) => self.yaesu_frequency_sent(1, hz, now),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    /// A frequency sent from here stays at least 200 ms, then until the server says it, and at most
    /// a second; without a moment it ends at once. Twice in a row.
    #[test]
    fn a_sent_frequency_holds_until_the_server_says_it() {
        let t0 = Instant::now();
        assert!(!pending_freq_ends(7_000, Some(t0), 7_000, t0 + ms(199)), "the least");
        assert!(pending_freq_ends(7_000, Some(t0), 7_000, t0 + ms(200)));
        assert!(!pending_freq_ends(7_000, Some(t0), 3_000, t0 + ms(1000)), "the server says another");
        assert!(pending_freq_ends(7_000, Some(t0), 3_000, t0 + ms(1001)), "the most");
        assert!(pending_freq_ends(7_000, None, 3_000, t0));
        let mut p = PanelHeld::default();
        let mut s = RadioState::default();
        for round in 0..2u64 {
            let t = t0 + ms(5000 * round);
            s.frequency_hz = 3_000;
            p.follow(&s, t);
            p.frequency_sent(7_000 + round, t);
            p.follow(&s, t + ms(500));
            assert_eq!(p.frequency_hz, 7_000 + round, "held while the server says the old one");
            s.frequency_hz = 7_000 + round;
            p.follow(&s, t + ms(600));
            assert_eq!((p.frequency_hz, p.pending_freq), (7_000 + round, None), "it said it");
            s.frequency_hz = 5_000;
            p.follow(&s, t + ms(700));
            assert_eq!(p.frequency_hz, 5_000, "followed again");
        }
    }

    /// The mode sent from here holds 500 ms on the TCI window's stamp, the filter edges taken again
    /// with it; a TCI control holds the mode too. A filter edge sent holds the edges until
    /// `accept_server_filter`, and a mode change from the server ends that.
    #[test]
    fn the_mode_and_the_filter_hold_by_their_own_rules() {
        let t0 = Instant::now();
        let mut p = PanelHeld::default();
        let mut s = RadioState::default();
        s.mode = 1;
        s.filter_low_hz = 100;
        s.filter_high_hz = 2800;
        p.follow(&s, t0);
        p.mode_sent(6, t0);
        s.mode = 1;
        p.follow(&s, t0 + MODE_ACCEPT_AFTER);
        assert_eq!(p.mode, 6, "at the edge");
        p.follow(&s, t0 + MODE_ACCEPT_AFTER + ms(1));
        assert_eq!(p.mode, 1, "just past it");
        p.control_sent(ControlId::AgcGain, t0 + ms(2000));
        s.mode = 5;
        p.follow(&s, t0 + ms(2400));
        assert_eq!(p.mode, 1, "a TCI control holds the mode too");
        p.follow(&s, t0 + ms(2501));
        assert_eq!(p.mode, 5);

        let t1 = t0 + ms(10_000);
        p.control_sent(ControlId::FilterLow, t1);
        s.filter_low_hz = 300;
        p.follow(&s, t1 + ms(10));
        assert_eq!(p.filter_low_hz, 100, "the edge sent from here holds");
        s.mode = 7;
        p.follow(&s, t1 + ms(20));
        assert_eq!((p.mode, p.filter_low_hz), (7, 300), "a mode from the server ends the filter's hold");
        p.control_sent(ControlId::FilterHigh, t1 + ms(30));
        s.filter_high_hz = 3000;
        p.follow(&s, t1 + ms(40));
        assert_eq!(p.filter_high_hz, 2800);
        p.control_sent(ControlId::Rx1AfGain, t1 + ms(50));
        assert!(p.filter_changed_at.is_some() && p.filter_changed_at != Some(t1 + ms(50)), "not a filter control");
    }

    /// A Yaesu: its mode and levels wait for its hold to end, its switches, RF gain and squelch
    /// also for it to be connected; each radio has its own hold, opened by its own controls.
    #[test]
    fn each_yaesu_holds_by_itself() {
        let t0 = Instant::now();
        let mut p = PanelHeld::default();
        let mut s = RadioState::default();
        s.yaesu_connected = true;
        s.yaesu2_connected = true;
        s.yaesu_rf_gain = 10;
        s.yaesu2_rf_gain = 20;
        p.follow(&s, t0);
        assert_eq!((p.yaesu[0].rf_gain, p.yaesu[1].rf_gain), (10, 20));
        p.control_sent(ControlId::Yaesu2RfGain, t0);
        s.yaesu_rf_gain = 11;
        s.yaesu2_rf_gain = 21;
        let mode_before = p.yaesu[1].mode;
        s.yaesu2_mode = mode_before + 2;
        s.yaesu2_feature_levels[6] = 2;
        p.follow(&s, t0 + YAESU_ACCEPT_AFTER);
        assert_eq!((p.yaesu[0].rf_gain, p.yaesu[1].rf_gain, p.yaesu[1].mode, p.yaesu[1].feature_levels[6]), (11, 20, mode_before, 0), "only radio 2 holds");
        p.follow(&s, t0 + YAESU_ACCEPT_AFTER + ms(1));
        assert_eq!((p.yaesu[1].rf_gain, p.yaesu[1].mode, p.yaesu[1].feature_levels[6], p.yaesu[1].changed_at), (21, mode_before + 2, 2, None));
        // Not connected: the mode and levels come, the rest waits and the hold stays.
        let t1 = t0 + ms(10_000);
        p.yaesu_sent(0, t1);
        s.yaesu_connected = false;
        s.yaesu_mode = p.yaesu[0].mode + 3;
        s.yaesu_squelch = 50;
        s.yaesu_feature_toggles = 0b101;
        p.follow(&s, t1 + YAESU_ACCEPT_AFTER + ms(1));
        assert_eq!((p.yaesu[0].mode, p.yaesu[0].squelch, p.yaesu[0].feature_toggles), (s.yaesu_mode, 0, 0));
        assert!(p.yaesu[0].changed_at.is_some());
        for (id, slot) in [(ControlId::YaesuSquelch, 0), (ControlId::YaesuRfPower, 0), (ControlId::Yaesu2Squelch, 1), (ControlId::Yaesu2RfPower, 1)] {
            assert_eq!(yaesu_slot_of(id), Some(slot), "{id:?}");
        }
        assert_eq!(yaesu_slot_of(ControlId::AgcGain), None);
    }

    /// The filter's hold ends with a new session on the same mode, and with a mode sent from here;
    /// each on its own, for no other way ends it there. Twice.
    #[test]
    fn the_filter_hold_ends_by_each_of_its_ways() {
        let t0 = Instant::now();
        let mut p = PanelHeld::default();
        let mut s = RadioState::default();
        s.mode = 1;
        for round in 1..=2u64 {
            let t = t0 + ms(10_000 * round);
            s.session_generation = round;
            s.filter_low_hz = 100;
            p.follow(&s, t);
            p.control_sent(ControlId::FilterLow, t);
            s.filter_low_hz = 200 + round as i32;
            p.follow(&s, t + ms(10));
            assert_eq!(p.filter_low_hz, 100, "held");
            s.session_generation = round + 10;
            p.follow(&s, t + ms(20));
            assert_eq!(p.filter_low_hz, 200 + round as i32, "a new session on the same mode ends it");

            p.control_sent(ControlId::FilterLow, t + ms(30));
            p.mode_sent(1, t + ms(40));
            assert_eq!(p.filter_changed_at, None, "a mode sent from here ends it");
        }
    }

    /// RX2's filter as RX1's: an edge sent from here holds against the server's, the server's mode
    /// changing ends it once the TCI window takes a mode, an edge pair 0..0 is no edge, and the
    /// hold's end takes the server's. Twice.
    #[test]
    fn rx2_s_filter_holds_as_rx1_s() {
        let t0 = Instant::now();
        let mut p = PanelHeld::default();
        let mut s = RadioState::default();
        (s.mode_rx2, s.filter_rx2_low_hz, s.filter_rx2_high_hz) = (1, 100, 2800);
        for round in 1..=2u64 {
            let t = t0 + ms(10_000 * round);
            p.follow(&s, t);
            assert_eq!((p.rx2_filter_low_hz, p.rx2_filter_high_hz), (s.filter_rx2_low_hz, s.filter_rx2_high_hz), "round {round}");
            (p.rx2_filter_low_hz, p.rx2_filter_high_hz) = (50, 3000);
            p.control_sent(ControlId::Rx2FilterLow, t);
            p.follow(&s, t + ms(10));
            assert_eq!((p.rx2_filter_low_hz, p.rx2_filter_high_hz), (50, 3000), "round {round}: held");
            assert!(!is_filter_edge(ControlId::Rx2FilterLow) && is_rx2_filter_edge(ControlId::Rx2FilterHigh));
            assert!(p.filter_changed_at.is_none(), "round {round}: not RX1's");
            // The server's mode ends it, not while the TCI window holds a mode off.
            p.control_sent(ControlId::AgcGain, t + ms(15));
            s.mode_rx2 = 1 + round as u8;
            p.follow(&s, t + ms(16));
            assert_eq!(p.rx2_filter_low_hz, 50, "round {round}: the window holds the mode off");
            p.follow(&s, t + ms(15) + MODE_ACCEPT_AFTER + ms(1));
            assert_eq!((p.rx2_filter_low_hz, p.rx2_filter_changed_at), (s.filter_rx2_low_hz, None), "round {round}: a mode ends it");
            // An edge pair 0..0 is not taken, and its hold's end takes the server's.
            p.control_sent(ControlId::Rx2FilterHigh, t + ms(30));
            p.rx2_filter_high_hz = 2500;
            (s.filter_rx2_low_hz, s.filter_rx2_high_hz) = (0, 0);
            p.follow(&s, t + ms(5_000));
            assert_eq!(p.rx2_filter_high_hz, 2500, "round {round}: no edges");
            (s.filter_rx2_low_hz, s.filter_rx2_high_hz) = (200 + round as i32, 2700);
            p.follow(&s, t + ms(5_010));
            assert_eq!((p.rx2_filter_low_hz, p.rx2_filter_high_hz, p.rx2_filter_changed_at), (200 + round as i32, 2700, None), "round {round}");
        }
    }

    /// Each filter edge sent as a number (as an app screen sends it, `set_control`) shows the value
    /// sent at once, opens its own filter's hold and no other, and holds against the server's old
    /// edge. Each of the four on its own, twice with other values.
    #[test]
    fn an_edge_sent_as_a_number_shows_what_was_sent() {
        let t0 = Instant::now();
        let mut s = RadioState::default();
        (s.mode, s.mode_rx2) = (1, 1);
        (s.filter_low_hz, s.filter_high_hz, s.filter_rx2_low_hz, s.filter_rx2_high_hz) = (100, 2_800, 150, 2_700);
        for round in 0..2i16 {
            for id in [ControlId::FilterLow, ControlId::FilterHigh, ControlId::Rx2FilterLow, ControlId::Rx2FilterHigh] {
                let at = format!("round {round}, {id:?}");
                let t = t0 + ms(10_000 * (round as u64 + 1));
                let mut p = PanelHeld::default();
                p.follow(&s, t);
                let sent: i16 = if matches!(id, ControlId::FilterLow | ControlId::Rx2FilterLow) { -50 - round } else { 3_000 + round };
                p.command_sent(&Command::SetControl(id, sent as u16), t);
                let edges = |p: &PanelHeld| [p.filter_low_hz, p.filter_high_hz, p.rx2_filter_low_hz, p.rx2_filter_high_hz];
                let mut want = [100, 2_800, 150, 2_700];
                let i = [ControlId::FilterLow, ControlId::FilterHigh, ControlId::Rx2FilterLow, ControlId::Rx2FilterHigh].iter().position(|x| *x == id).unwrap();
                want[i] = i32::from(sent);
                assert_eq!(edges(&p), want, "{at}: shown at once");
                let rx2 = i >= 2;
                assert_eq!((p.filter_changed_at.is_some(), p.rx2_filter_changed_at.is_some()), (!rx2, rx2), "{at}: its own hold only");
                p.follow(&s, t + ms(500));
                assert_eq!(edges(&p), want, "{at}: held against the server's");
            }
        }
    }

    /// RX2's mode sent from here ends RX2's filter hold, as RX1's mode does RX1's and the desktop's
    /// does: the new mode's edges come from the server at once. A filter sent after the mode holds
    /// again. Twice.
    #[test]
    fn rx2_s_mode_sent_from_here_ends_its_filter_hold() {
        let t0 = Instant::now();
        let mut p = PanelHeld::default();
        let mut s = RadioState::default();
        (s.mode_rx2, s.filter_rx2_low_hz, s.filter_rx2_high_hz) = (1, 100, 2_800);
        for round in 1..=2u64 {
            let t = t0 + ms(10_000 * round);
            p.follow(&s, t);
            p.command_sent(&Command::SetControl(ControlId::Rx2FilterHigh, 3_000), t);
            assert!(p.rx2_filter_changed_at.is_some(), "round {round}");
            let mode = if round == 1 { 0 } else { 1 };
            p.command_sent(&Command::SetModeRx2(mode), t + ms(10));
            assert_eq!(p.rx2_filter_changed_at, None, "round {round}: the mode ends it");
            (s.mode_rx2, s.filter_rx2_low_hz, s.filter_rx2_high_hz) = (mode, -2_800 - round as i32, -100);
            p.follow(&s, t + ms(20));
            assert_eq!((p.rx2_filter_low_hz, p.rx2_filter_high_hz), (-2_800 - round as i32, -100), "round {round}: the new mode's edges");
            // A filter after the mode holds.
            p.command_sent(&Command::SetControl(ControlId::Rx2FilterLow, (-2_400i16) as u16), t + ms(30));
            p.follow(&s, t + ms(40));
            assert_eq!(p.rx2_filter_low_hz, -2_400, "round {round}: a filter after the mode holds");
            (s.filter_rx2_low_hz, s.filter_rx2_high_hz) = (100, 2_800);
            s.mode_rx2 = 1;
            p.follow(&s, t + ms(5_000));
        }
    }

    /// RX2's frequency sent from here holds against the server's old one as RX1's does: past the
    /// least time once the server says it, or after the most; then the server's again. Twice.
    #[test]
    fn rx2_s_frequency_sent_holds_as_rx1_s() {
        let t0 = Instant::now();
        let mut p = PanelHeld::default();
        let mut s = RadioState::default();
        s.frequency_rx2_hz = 7_100_000;
        for round in 1..=2u64 {
            let t = t0 + ms(10_000 * round);
            p.follow(&s, t);
            let sent = 3_600_000 + round;
            p.command_sent(&Command::SetFrequencyRx2(sent), t);
            p.follow(&s, t + ms(100));
            assert_eq!(p.rx2_frequency_hz, sent, "round {round}: held against the old one");
            // The server says it before the least time: still held, then it ends.
            s.frequency_rx2_hz = sent;
            p.follow(&s, t + ms(150));
            assert!(p.rx2_pending_freq.is_some(), "round {round}: within the least time");
            p.follow(&s, t + ms(250));
            assert_eq!(p.rx2_pending_freq, None, "round {round}: read back");
            s.frequency_rx2_hz = 7_100_000 + round;
            p.follow(&s, t + ms(300));
            assert_eq!(p.rx2_frequency_hz, 7_100_000 + round, "round {round}: the server's again");
            // Never read back: it ends after the most.
            p.command_sent(&Command::SetFrequencyRx2(sent + 10), t + ms(400));
            p.follow(&s, t + ms(1_300));
            assert_eq!(p.rx2_frequency_hz, sent + 10, "round {round}: within the most");
            p.follow(&s, t + ms(1_500));
            assert_eq!(p.rx2_frequency_hz, 7_100_000 + round, "round {round}: past the most");
        }
    }

    /// A band taken back on RX2 sends the mode and then the edges: the server's old mode and edges
    /// that come after them do not end the edges' hold, and the new mode with the new edges is taken.
    /// Twice, each band its own mode.
    #[test]
    fn rx2_s_old_mode_echo_keeps_the_edges_sent_after_the_mode() {
        let t0 = Instant::now();
        let mut p = PanelHeld::default();
        let mut s = RadioState::default();
        (s.mode_rx2, s.filter_rx2_low_hz, s.filter_rx2_high_hz) = (1, 100, 2_800);
        for round in 1..=2u64 {
            let t = t0 + ms(10_000 * round);
            p.follow(&s, t);
            let (mode, low, high) = if round == 1 { (0u8, -2_400i16, -100i16) } else { (1, 150, 2_700) };
            p.command_sent(&Command::SetModeRx2(mode), t);
            p.command_sent(&Command::SetControl(ControlId::Rx2FilterLow, low as u16), t + ms(1));
            p.command_sent(&Command::SetControl(ControlId::Rx2FilterHigh, high as u16), t + ms(2));
            // The old mode and edges, still in the server's state.
            p.follow(&s, t + ms(50));
            assert_eq!((p.rx2_filter_low_hz, p.rx2_filter_high_hz), (i32::from(low), i32::from(high)), "round {round}: an old echo");
            assert!(p.rx2_filter_changed_at.is_some(), "round {round}: the hold stands");
            // The new mode and edges.
            (s.mode_rx2, s.filter_rx2_low_hz, s.filter_rx2_high_hz) = (mode, i32::from(low), i32::from(high));
            p.follow(&s, t + ms(5_000));
            assert_eq!((p.rx2_mode, p.rx2_filter_low_hz, p.rx2_filter_high_hz), (mode, i32::from(low), i32::from(high)), "round {round}: the new");
            (s.mode_rx2, s.filter_rx2_low_hz, s.filter_rx2_high_hz) = (if round == 1 { 1 } else { 0 }, 100, 2_800);
            p.follow(&s, t + ms(9_000));
        }
    }

    /// A frequency sent from here ends exactly at the hold's edges, RX1's and RX2's alike: with the
    /// server saying it, not at 199 ms and at 200 ms; without it, not at 1000 ms and at 1001 ms.
    #[test]
    fn a_frequency_hold_ends_at_its_edges_on_both_receivers() {
        let t0 = Instant::now();
        for rx2 in [false, true] {
            for (echo, last_held, first_free) in [(true, 199, 200), (false, 1_000, 1_001)] {
                let mut p = PanelHeld::default();
                let mut s = RadioState::default();
                p.follow(&s, t0);
                // Twice on the same holds, each time to another frequency.
                for pass in 0..2u64 {
                    let t = t0 + ms(100 + 5_000 * pass);
                    let sent = 7_100_000 + 1_000 * pass;
                    p.command_sent(&if rx2 { Command::SetFrequencyRx2(sent) } else { Command::SetFrequency(sent) }, t);
                    let says = if echo { sent } else { 3_600_000 + pass };
                    if rx2 { s.frequency_rx2_hz = says } else { s.frequency_hz = says }
                    let pending = |p: &PanelHeld| if rx2 { p.rx2_pending_freq.is_some() } else { p.pending_freq.is_some() };
                    p.follow(&s, t + ms(last_held));
                    assert!(pending(&p), "rx2 {rx2}, echo {echo}, pass {pass}: held at {last_held} ms");
                    p.follow(&s, t + ms(first_free));
                    assert!(!pending(&p), "rx2 {rx2}, echo {echo}, pass {pass}: ended at {first_free} ms");
                }
            }
        }
    }

    /// A Yaesu's power sent from here shows until the radio reads it back, also past the radio's
    /// own hold, or for at most `YAESU_POWER_HOLD_MAX`; each radio its own. Twice.
    #[test]
    fn a_yaesu_s_power_waits_for_the_radio_to_read_it_back() {
        let t0 = Instant::now();
        let mut p = PanelHeld::default();
        let mut s = RadioState::default();
        (s.yaesu_connected, s.yaesu2_connected) = (true, true);
        (s.yaesu_tx_power, s.yaesu2_tx_power) = (30, 40);
        for round in 1..=2u64 {
            let t = t0 + ms(20_000 * round);
            p.follow(&s, t);
            assert_eq!((p.yaesu[0].rf_power, p.yaesu[1].rf_power), (30, 40), "round {round}: the radio's");
            // Read back: it ends at once.
            p.control_value_sent(ControlId::YaesuRfPower, 50, t);
            assert_eq!(p.yaesu[0].rf_power, 50, "round {round}: shown at once");
            let past_hold = t + YAESU_ACCEPT_AFTER + ms(1);
            p.follow(&s, past_hold);
            assert_eq!((p.yaesu[0].rf_power, p.yaesu[1].rf_power), (50, 40), "round {round}: waits past the radio's hold");
            s.yaesu_tx_power = 50;
            p.follow(&s, past_hold + ms(1));
            assert_eq!((p.yaesu[0].rf_power, p.yaesu[0].power_pending), (50, None), "round {round}: read back");
            s.yaesu_tx_power = 30;
            p.follow(&s, past_hold + ms(2));
            assert_eq!(p.yaesu[0].rf_power, 30, "round {round}: the radio's again");
            // Never read back: it ends at three seconds, by the number and not the constant.
            let t = t + ms(10_000);
            p.control_value_sent(ControlId::Yaesu2RfPower, 70, t);
            p.follow(&s, t + ms(2_999));
            assert_eq!((p.yaesu[0].rf_power, p.yaesu[1].rf_power), (30, 70), "round {round}: radio 2 waits, radio 1 not");
            assert_eq!(p.yaesu[1].power_pending, Some((70, t)), "round {round}");
            p.follow(&s, t + ms(3_000));
            assert_eq!((p.yaesu[1].rf_power, p.yaesu[1].power_pending), (40, None), "round {round}: at the most");
            // The roles swapped: radio 2 read back, radio 1 never; and a radio's own value after
            // the read back is taken at once.
            let t = t + ms(10_000);
            p.control_value_sent(ControlId::YaesuRfPower, 60, t);
            p.control_value_sent(ControlId::Yaesu2RfPower, 80, t);
            s.yaesu2_tx_power = 80;
            p.follow(&s, t + YAESU_ACCEPT_AFTER + ms(1));
            assert_eq!((p.yaesu[0].rf_power, p.yaesu[1].rf_power, p.yaesu[1].power_pending), (60, 80, None), "round {round}: radio 2 read back");
            s.yaesu2_tx_power = 45;
            p.follow(&s, t + YAESU_ACCEPT_AFTER + ms(2));
            assert_eq!(p.yaesu[1].rf_power, 45, "round {round}: the radio's next value at once");
            p.follow(&s, t + ms(2_999));
            assert_eq!(p.yaesu[0].rf_power, 60, "round {round}: radio 1 waits");
            p.follow(&s, t + ms(3_000));
            assert_eq!((p.yaesu[0].rf_power, p.yaesu[0].power_pending), (30, None), "round {round}: radio 1 at the most");
            s.yaesu2_tx_power = 40;
        }
        assert!(yaesu_power_pending_ends(5, None, 4, t0), "no moment known");
        assert_eq!((yaesu_power_slot(ControlId::Yaesu2RfPower), yaesu_power_slot(ControlId::YaesuRfGain)), (Some(1), None));
    }

    /// The edge of a session: a change stamped at the very moment the session began belongs to
    /// it and stays, one a moment before goes, and without a start nothing stays.
    #[test]
    fn a_change_at_the_start_of_a_session_belongs_to_it() {
        let start = Instant::now() + ms(5_000);
        assert_eq!(kept_in_new_session(Some(start), Some(start)), Some(start), "at the start itself");
        assert_eq!(kept_in_new_session(Some(start + ms(1)), Some(start)), Some(start + ms(1)));
        assert_eq!(kept_in_new_session(Some(start - ms(1)), Some(start)), None, "a moment before");
        assert_eq!(kept_in_new_session(Some(start), None), None, "no start known");
        assert_eq!(kept_in_new_session(None, Some(start)), None);
    }

    /// A new session ends the holds of changes made before it began, and keeps those made since: a
    /// change sent after the engine began the session and before the first poll that sees it. For
    /// each hold, twice.
    #[test]
    fn a_change_made_since_the_session_began_keeps_its_hold() {
        let t0 = Instant::now();
        let mut p = PanelHeld::default();
        let mut s = RadioState::default();
        s.yaesu_connected = true;
        s.yaesu2_connected = true;
        for round in 1..=2u64 {
            let t = t0 + ms(10_000 * round);
            s.session_generation = round * 2;
            (s.filter_rx2_low_hz, s.filter_rx2_high_hz, s.yaesu_tx_power, s.yaesu2_tx_power) = (120, 2_700, 15, 25);
            p.follow(&s, t);
            let stamps = |p: &PanelHeld| {
                [
                    p.tci.changed_at,
                    p.filter_changed_at,
                    p.rx2_filter_changed_at,
                    p.pending_freq.map(|x| x.1),
                    p.rx2_pending_freq.map(|x| x.1),
                    p.yaesu[0].changed_at,
                    p.yaesu[1].changed_at,
                    p.yaesu[0].power_pending.map(|x| x.1),
                    p.yaesu[1].power_pending.map(|x| x.1),
                ]
            };
            let send = |p: &mut PanelHeld, at: Instant| {
                p.control_sent(ControlId::AgcGain, at);
                p.control_sent(ControlId::FilterLow, at);
                p.control_value_sent(ControlId::Rx2FilterLow, 250 + round as u16, at);
                p.control_value_sent(ControlId::YaesuRfPower, 50 + round as u16, at);
                p.control_value_sent(ControlId::Yaesu2RfPower, 60 + round as u16, at);
                p.control_sent(ControlId::YaesuRfGain, at);
                p.control_sent(ControlId::Yaesu2RfGain, at);
                p.frequency_sent(7_100_000 + round, at);
                p.rx2_frequency_sent(3_600_000 + round, at);
            };
            // Before the session began: gone with it.
            send(&mut p, t);
            (s.session_generation, s.session_started_at) = (round * 2 + 1, Some(t + ms(5)));
            p.follow(&s, t + ms(10));
            assert_eq!(stamps(&p), [None; 9], "round {round}: made before it began");
            assert_eq!(p.rx2_frequency_hz, s.frequency_rx2_hz, "round {round}: RX2's frequency the server's");
            assert_eq!((p.tci.agc_gain, p.frequency_hz), (s.agc_gain, s.frequency_hz), "round {round}: the server's values taken");
            assert_eq!(
                (p.rx2_filter_low_hz, p.yaesu[0].rf_power, p.yaesu[1].rf_power),
                (s.filter_rx2_low_hz, u16::from(s.yaesu_tx_power), u16::from(s.yaesu2_tx_power)),
                "round {round}: RX2's edge and both powers the server's"
            );
            // Since it began, before the poll that sees it: kept, and so are the values against the
            // server's older ones.
            (s.session_generation, s.session_started_at) = (round * 2 + 100, Some(t + ms(20)));
            send(&mut p, t + ms(25));
            let shown = (p.tci.agc_gain, p.frequency_hz, p.yaesu[0].rf_gain);
            assert_eq!(shown.1, 7_100_000 + round, "round {round}: the frequency sent");
            (s.agc_gain, s.frequency_hz, s.yaesu_rf_gain) = (60 + round as i16, 3_500_000 + round, 70 + round as u8);
            (s.filter_rx2_low_hz, s.filter_rx2_high_hz, s.yaesu_tx_power, s.yaesu2_tx_power) = (90 + round as i32, 2_600, 10, 20);
            p.follow(&s, t + ms(30));
            assert_eq!(
                (p.rx2_filter_low_hz, p.yaesu[0].rf_power, p.yaesu[1].rf_power),
                (250 + round as i32, 50 + round as u16, 60 + round as u16),
                "round {round}: RX2's edge and both powers held against the server"
            );
            assert_eq!(
                (p.yaesu[0].power_pending.map(|x| x.0), p.yaesu[1].power_pending.map(|x| x.0)),
                (Some(50 + round as u16), Some(60 + round as u16)),
                "round {round}: still waiting"
            );
            assert_eq!(stamps(&p), [Some(t + ms(25)); 9], "round {round}: made since it began");
            assert_eq!(p.rx2_frequency_hz, 3_600_000 + round, "round {round}: RX2's frequency held against the server");
            assert_eq!((p.tci.agc_gain, p.frequency_hz, p.yaesu[0].rf_gain), shown, "round {round}: held against the server");
        }
    }

    /// Each Yaesu's hold, opened by each of its own controls, ends with a new session, the second
    /// radio's as the first's; its switches come in while it is connected. Twice.
    #[test]
    fn both_yaesus_end_their_hold_with_a_new_session() {
        let t0 = Instant::now();
        let mut p = PanelHeld::default();
        let mut s = RadioState::default();
        s.yaesu_connected = true;
        s.yaesu2_connected = true;
        for round in 1..=2u64 {
            let t = t0 + ms(10_000 * round);
            s.session_generation = round;
            p.follow(&s, t);
            let before = (p.yaesu[0].rf_gain, p.yaesu[1].rf_gain, p.yaesu[0].feature_toggles, p.yaesu[1].feature_toggles);
            for (id, slot) in [(ControlId::YaesuRfGain, 0usize), (ControlId::Yaesu2RfGain, 1)] {
                p.control_sent(id, t);
                assert_eq!(p.yaesu[slot].changed_at, Some(t), "{id:?}");
            }
            s.yaesu_rf_gain = 30 + round as u8;
            s.yaesu2_rf_gain = 40 + round as u8;
            s.yaesu_feature_toggles = 0b11;
            s.yaesu2_feature_toggles = 0b101;
            p.follow(&s, t + ms(10));
            assert_eq!((p.yaesu[0].rf_gain, p.yaesu[1].rf_gain, p.yaesu[0].feature_toggles, p.yaesu[1].feature_toggles), before, "both hold");
            s.session_generation = round + 10;
            p.follow(&s, t + ms(20));
            assert_eq!(
                (p.yaesu[0].rf_gain, p.yaesu[1].rf_gain, p.yaesu[0].feature_toggles, p.yaesu[1].feature_toggles),
                (30 + round as u16, 40 + round as u16, 0b11, 0b101),
                "a new session ends both"
            );
        }
    }

    /// A new session ends every hold at once, and the new session's values come in; a hold
    /// opened in it holds again. Twice.
    #[test]
    fn a_new_session_ends_every_hold() {
        let t0 = Instant::now();
        let mut p = PanelHeld::default();
        let mut s = RadioState::default();
        s.yaesu_connected = true;
        for round in 1..=2u64 {
            let t = t0 + ms(10_000 * round);
            s.session_generation = round;
            p.follow(&s, t);
            p.frequency_sent(9_000, t);
            p.mode_sent(6, t);
            p.control_sent(ControlId::FilterLow, t);
            p.control_sent(ControlId::YaesuRfGain, t);
            s.session_generation = round + 10;
            s.frequency_hz = 1_000 + round;
            s.mode = 2;
            s.filter_low_hz = 150;
            s.rit_offset = 40;
            s.yaesu_rf_gain = 30;
            p.follow(&s, t + ms(10));
            assert_eq!((p.frequency_hz, p.mode, p.filter_low_hz, p.tci.rit_offset, p.yaesu[0].rf_gain), (1_000 + round, 2, 150, 40, 30));
            p.control_sent(ControlId::RitOffset, t + ms(20));
            s.rit_offset = 50;
            p.follow(&s, t + ms(30));
            assert_eq!(p.tci.rit_offset, 40, "the same session: held again");
        }
    }

    /// A Yaesu frequency sent from here is shown while the radio still says the old one, for at
    /// most `YAESU_FREQ_HOLD_MAX`; when the radio says it, from `YAESU_FREQ_HOLD_LEAST` on the
    /// radio's. Only on its own radio. Both radios, twice each on one object.
    #[test]
    fn a_yaesu_frequency_sent_holds_until_the_radio_says_it() {
        let t = Instant::now();
        let mut h = PanelHeld::default();
        let mut s = RadioState::default();
        (s.yaesu_freq_a, s.yaesu2_freq_a) = (14_200_000, 7_100_000);
        h.follow(&s, t);
        for round in 0..2u64 {
            for slot in 0..2usize {
                let at = format!("round {round} radio {slot}");
                let other = 1 - slot;
                let start = t + ms(round * 10_000 + slot as u64 * 5_000);
                let old = h.yaesu_freq_hz[slot];
                let sent = old + 100;
                let other_was = h.yaesu_freq_hz[other];
                h.yaesu_frequency_sent(slot as u8, sent, start);
                h.follow(&s, start + ms(900));
                assert_eq!(h.yaesu_freq_hz[slot], sent, "{at}: the radio still says the old one");
                assert_eq!(h.yaesu_freq_hz[other], other_was, "{at}: the other radio is its own");
                h.follow(&s, start + ms(1_001));
                assert_eq!(h.yaesu_freq_hz[slot], old, "{at}: the radio never said it");
                h.yaesu_frequency_sent(slot as u8, sent, start + ms(2_000));
                if slot == 0 { s.yaesu_freq_a = sent } else { s.yaesu2_freq_a = sent }
                h.follow(&s, start + ms(2_050));
                assert!(h.yaesu_pending_freq[slot].is_some(), "{at}: said at once, held a while");
                h.follow(&s, start + ms(2_120));
                assert_eq!((h.yaesu_freq_hz[slot], h.yaesu_pending_freq[slot]), (sent, None), "{at}: the radio says it");
            }
        }
    }

    /// A new session ends a Yaesu frequency's hold sent before it began, and keeps one sent since:
    /// the old shows the radio's frequency of the new session at once, the fresh its own. Both
    /// radios in both roles, two new sessions on one set of holds.
    #[test]
    fn a_new_session_ends_a_yaesu_frequency_sent_before_it() {
        let t = Instant::now();
        let mut h = PanelHeld::default();
        let mut s = RadioState::default();
        (s.yaesu_freq_a, s.yaesu2_freq_a, s.session_generation) = (14_200_000, 7_100_000, 1);
        h.follow(&s, t);
        for round in 0..2u64 {
            let start = t + ms(10_000 * (round + 1));
            // The first round radio 1 is sent before the new session and radio 2 after it began;
            // the second round the other way round.
            let (old, fresh) = if round == 0 { (0usize, 1usize) } else { (1, 0) };
            let sent = |slot: usize| [14_250_000, 7_150_000][slot] + round;
            let radio = |slot: usize| [14_300_000, 7_200_000][slot] + round;
            h.yaesu_frequency_sent(old as u8, sent(old), start);
            s.session_generation += 1;
            s.session_started_at = Some(start + ms(10));
            h.yaesu_frequency_sent(fresh as u8, sent(fresh), start + ms(20));
            (s.yaesu_freq_a, s.yaesu2_freq_a) = (radio(0), radio(1));
            h.follow(&s, start + ms(30));
            assert_eq!((h.yaesu_freq_hz[old], h.yaesu_pending_freq[old]), (radio(old), None), "round {round}: the one of the last session ends");
            assert_eq!(
                (h.yaesu_freq_hz[fresh], h.yaesu_pending_freq[fresh]),
                (sent(fresh), Some((sent(fresh), start + ms(20)))),
                "round {round}: the fresh one holds"
            );
            h.follow(&s, start + ms(2_000));
            assert_eq!((h.yaesu_freq_hz[fresh], h.yaesu_pending_freq[fresh]), (radio(fresh), None), "round {round}: and ends in its time");
            assert_eq!(h.yaesu_freq_hz[old], radio(old), "round {round}");
        }
    }

    /// A Yaesu control sent from a screen shows its value at once: a switch its bit, a level its
    /// index, and a control the radio is not read back for only opens the hold. The server's old
    /// value is not taken while the hold runs. Both radios, twice each.
    #[test]
    fn a_yaesu_control_sent_shows_its_value_at_once() {
        let t = Instant::now();
        let s = RadioState::default();
        for round in 0..2u64 {
            for slot in 0..2u8 {
                let at = format!("round {round} radio {slot}");
                let y = slot as usize;
                let mut h = PanelHeld::default();
                let now = t + ms(round * 10_000);
                h.follow(&s, now);
                let other = h.yaesu[1 - y].clone();
                h.command_sent(&Command::SetYaesuControl(slot, 3, 1), now);
                h.command_sent(&Command::SetYaesuControl(slot, 8, 5), now);
                h.follow(&s, now + ms(100));
                assert_eq!(h.yaesu[y].feature_toggles, 1 << 3, "{at}: the switch");
                assert_eq!(h.yaesu[y].feature_levels[8], 5, "{at}: the level");
                assert_eq!(h.yaesu[1 - y], other, "{at}: the other radio");
                h.command_sent(&Command::SetYaesuControl(slot, 3, 0), now + ms(200));
                assert_eq!(h.yaesu[y].feature_toggles, 0, "{at}: the switch off");
                let before = h.yaesu[y].clone();
                h.command_sent(&Command::SetYaesuControl(slot, 20, 300), now + ms(300));
                assert_eq!((h.yaesu[y].feature_toggles, h.yaesu[y].feature_levels), (before.feature_toggles, before.feature_levels), "{at}: a frequency");
                assert_eq!(h.yaesu[y].changed_at, Some(now + ms(300)), "{at}: it holds");
            }
        }
    }

    /// Each command that opens a hold opens the same one as its own method, and one that opens
    /// none changes nothing. Twice on one object.
    #[test]
    fn a_sent_command_opens_the_hold_of_its_own_method() {
        let t = Instant::now();
        let cases: Vec<(Command, Box<dyn Fn(&mut PanelHeld, Instant)>)> = vec![
            (Command::SetFrequency(7_100_000), Box::new(|h, n| h.frequency_sent(7_100_000, n))),
            (Command::SetMode(3), Box::new(|h, n| h.mode_sent(3, n))),
            (Command::SetControl(ControlId::AgcGain, 30), Box::new(|h, n| h.control_value_sent(ControlId::AgcGain, 30, n))),
            (Command::SetControl(ControlId::FilterHigh, 2_400), Box::new(|h, n| h.control_value_sent(ControlId::FilterHigh, 2_400, n))),
            (Command::SetControl(ControlId::Rx2FilterLow, 200), Box::new(|h, n| h.control_value_sent(ControlId::Rx2FilterLow, 200, n))),
            (Command::SetControl(ControlId::Yaesu2RfPower, 50), Box::new(|h, n| h.control_value_sent(ControlId::Yaesu2RfPower, 50, n))),
            (Command::SetModeRx2(3), Box::new(|h, n| h.rx2_mode_sent(3, n))),
            (Command::SetFrequencyRx2(3_600_000), Box::new(|h, n| h.rx2_frequency_sent(3_600_000, n))),
            (Command::SetYaesuMode(2), Box::new(|h, n| h.yaesu_sent(0, n))),
            (Command::SetYaesu2Mode(2), Box::new(|h, n| h.yaesu_sent(1, n))),
            (Command::SetYaesuControl(1, 4, 1), Box::new(|h, n| h.yaesu_control_sent(1, 4, 1, n))),
            (Command::SetYaesuControl(0, 3, 1), Box::new(|h, n| h.yaesu_control_sent(0, 3, 1, n))),
            (Command::SetYaesuFreq(14_200_100), Box::new(|h, n| h.yaesu_frequency_sent(0, 14_200_100, n))),
            (Command::SetYaesu2Freq(7_100_100), Box::new(|h, n| h.yaesu_frequency_sent(1, 7_100_100, n))),
            (Command::SetTxGain(0.5), Box::new(|_, _| {})),
        ];
        for round in 0..2u64 {
            for (i, (c, own)) in cases.iter().enumerate() {
                let now = t + ms(round * 100);
                let mut by_command = PanelHeld::default();
                let mut by_method = PanelHeld::default();
                by_command.command_sent(c, now);
                own(&mut by_method, now);
                assert!(by_command == by_method, "round {round}: case {i}");
            }
        }
    }
}
