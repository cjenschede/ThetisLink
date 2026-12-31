// SPDX-License-Identifier: GPL-2.0-or-later
//! The Thetis meter while the radio software tunes. The server says that power apart from the S-meter
//! (`ControlId::TunePower`), which goes on in dBm meanwhile: here the two become the one value and
//! the one scale every meter draws. And for how long after watts the S reading may not be there yet.

use std::time::{Duration, Instant};

/// How long a power counts after the last one: they come ten times a second. After the end of a
/// Tune one that still comes within this is of before it; later ones are of a Tune whose start was
/// lost on the way.
const POWER_FOR: Duration = Duration::from_millis(500);

/// How long after the watts a missing S reading is one that still has to come: the server forgets its
/// readings at the end of a transmission, and sends none until the radio software says the next.
const READING_BACK_WITHIN: Duration = Duration::from_secs(1);

/// Whether an S-meter value is a reading; `SMETER_NO_DATA_DBM` and what lies below it is none.
pub fn has_signal(dbm: f32) -> bool {
    dbm > crate::state::SMETER_NO_DATA_DBM + 1.0
}

#[derive(Clone, Debug, Default)]
pub struct TuneMeter {
    /// The last power and when it came; `None` once the Tune is over.
    power: Option<(f32, Instant)>,
    /// The watts the meter shows since the last tick, so its value and its scale change together;
    /// `signal` is what it goes back to when the Tune ends.
    shown: Option<f32>,
    signal: f32,
    /// When the radio software last said it does not tune; `None` while it does, or never said.
    ended: Option<Instant>,
    /// When the meter last was in watts, and whether that was shortly before the last tick.
    watts_at: Option<Instant>,
    after_watts: bool,
    /// The last S reading of RX1 and of RX2 since the meter was in watts.
    since_watts: [Option<f32>; 2],
}

impl TuneMeter {
    pub fn power(&mut self, watts: f32, now: Instant) {
        if self.ended.is_none_or(|at| now.saturating_duration_since(at) > POWER_FOR) {
            self.power = Some((watts, now));
        }
    }

    /// The radio software says whether it tunes.
    pub fn tunes(&mut self, on: bool, now: Instant) {
        self.ended = (!on).then_some(now);
        if !on {
            self.power = None;
        }
    }

    /// The S reading of a receiver (0 or 1) as the meters take it. Shortly after a transmission one
    /// that is missing after there was one is a gap: a receiver that starts again may say its old
    /// level, then none, then the new one, and the last one said stands meanwhile.
    pub fn signal(&mut self, receiver: usize, dbm: f32) -> f32 {
        let last = &mut self.since_watts[receiver.min(1)];
        if has_signal(dbm) {
            *last = Some(dbm);
            return dbm;
        }
        last.filter(|_| self.after_watts).unwrap_or(dbm)
    }

    /// An S-meter reading came in: what the meter shows now.
    pub fn reading(&mut self, signal: f32) -> f32 {
        self.signal = signal;
        self.shown.unwrap_or(signal)
    }

    /// One tick: what the meter (`smeter`) shows and whether it is watts. A transmission of our own
    /// goes before a Tune: the S-meter packet then carries its power.
    pub fn step(&mut self, own_tx: bool, smeter: &mut f32, now: Instant) -> bool {
        if own_tx || self.power.is_some_and(|(_, at)| now.saturating_duration_since(at) > POWER_FOR) {
            self.power = None;
        }
        match self.power {
            Some((watts, _)) => {
                if self.shown.is_none() {
                    self.signal = *smeter;
                }
                *smeter = watts;
            }
            None if self.shown.is_some() => *smeter = self.signal,
            None => {}
        }
        self.shown = self.power.map(|(watts, _)| watts);
        let in_watts = own_tx || self.shown.is_some();
        if in_watts {
            self.watts_at = Some(now);
            self.since_watts = [None; 2];
        }
        self.after_watts = !in_watts && self.watts_at.is_some_and(|at| now.saturating_duration_since(at) <= READING_BACK_WITHIN);
        in_watts
    }

    /// Whether the meter was in watts until a moment ago, so that an S reading that is missing is
    /// still to come.
    pub fn after_watts(&self) -> bool {
        self.after_watts
    }

    /// The watts of a Tune the meter shows now.
    pub fn watts(&self) -> Option<f32> {
        self.shown
    }

    /// The session is gone: the meter back to the signal, and nothing kept.
    pub fn forget(&mut self, smeter: &mut f32) {
        if self.shown.is_some() {
            *smeter = self.signal;
        }
        *self = Self::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A Tune on the meter, twice: the watts and their scale come and go together, what the S-meter
    /// says meanwhile waits, and after it the meter is at the last signal and not at the watts. It
    /// ends with the word of the radio software, or when the power stops coming.
    #[test]
    fn the_meter_shows_the_power_of_a_tune_and_goes_back_to_the_signal() {
        let start = Instant::now();
        let mut m = TuneMeter::default();
        let mut smeter = -73.0;
        for pass in 0..2u64 {
            let at = |ms: u64| start + Duration::from_millis(pass * 10_000 + ms);
            assert!(!m.step(false, &mut smeter, at(0)));
            m.power(50.0, at(10));
            assert_eq!((smeter, m.watts()), (-73.0, None), "pass {pass}: not before its scale");
            assert!(m.step(false, &mut smeter, at(20)));
            assert_eq!((smeter, m.watts()), (50.0, Some(50.0)), "pass {pass}");
            assert_eq!(m.reading(-120.0), 50.0, "pass {pass}: the S-meter goes on meanwhile");
            m.power(52.0, at(110));
            assert!(m.step(false, &mut smeter, at(610)), "pass {pass}: half a second");
            assert_eq!(smeter, 52.0);
            assert!(!m.step(false, &mut smeter, at(611)), "pass {pass}: the power stopped coming");
            assert_eq!((smeter, m.watts()), (-120.0, None), "pass {pass}");
            smeter = m.reading(-74.0);
            assert_eq!(smeter, -74.0);
            m.power(40.0, at(700));
            assert!(m.step(false, &mut smeter, at(700)));
            m.tunes(false, at(705));
            assert_eq!(m.reading(-74.0), 40.0, "pass {pass}: the value waits for the scale");
            assert!(!m.step(false, &mut smeter, at(710)), "pass {pass}: the Tune is over");
            assert_eq!(smeter, -74.0);
            // A power of before its end that comes after it, and then a Tune of which the start was
            // lost: not the first, and the second once it goes on.
            m.power(41.0, at(715));
            m.power(41.0, at(1_205));
            assert!(!m.step(false, &mut smeter, at(1_205)), "pass {pass}: late");
            assert_eq!(smeter, -74.0);
            m.power(42.0, at(1_206));
            assert!(m.step(false, &mut smeter, at(1_206)), "pass {pass}: its start was lost");
            // The next Tune right after the end: from its first power.
            m.tunes(false, at(1_300));
            assert!(!m.step(false, &mut smeter, at(1_300)));
            m.tunes(true, at(1_310));
            m.power(43.0, at(1_320));
            assert!(m.step(false, &mut smeter, at(1_320)), "pass {pass}: at once");
            assert_eq!(smeter, 43.0);
            m.tunes(false, at(1_330));
            assert!(!m.step(false, &mut smeter, at(1_330)));
            smeter = m.reading(-73.0);
        }
    }

    /// The moment after the watts, of an over and of a Tune: it ends by itself, starts anew with each,
    /// and is not there before any, nor after a session that went. Twice.
    #[test]
    fn the_moment_after_the_watts_lasts_a_second() {
        let start = Instant::now();
        let mut m = TuneMeter::default();
        let mut smeter = -73.0;
        for pass in 0..2u64 {
            let at = |ms: u64| start + Duration::from_millis(pass * 10_000 + ms);
            m.step(false, &mut smeter, at(0));
            assert!(!m.after_watts(), "pass {pass}: before any");
            m.step(true, &mut smeter, at(10));
            assert!(!m.after_watts(), "pass {pass}: during the over");
            m.step(false, &mut smeter, at(20));
            assert!(m.after_watts(), "pass {pass}");
            m.step(false, &mut smeter, at(1_010));
            assert!(m.after_watts(), "pass {pass}: until a second after");
            m.step(false, &mut smeter, at(1_011));
            assert!(!m.after_watts(), "pass {pass}");
            m.power(50.0, at(2_000));
            m.step(false, &mut smeter, at(2_000));
            assert!(!m.after_watts(), "pass {pass}: a Tune");
            m.tunes(false, at(2_100));
            m.step(false, &mut smeter, at(2_100));
            assert!(m.after_watts(), "pass {pass}: its end");
            m.forget(&mut smeter);
            m.step(false, &mut smeter, at(2_110));
            assert!(!m.after_watts(), "pass {pass}: the session gone");
        }
    }

    /// Shortly after the watts a reading that is missing leaves the last one, for each receiver its
    /// own: not one of before the watts, and not once that moment is over. Twice.
    #[test]
    fn a_gap_after_the_first_reading_leaves_the_reading() {
        let start = Instant::now();
        let mut m = TuneMeter::default();
        let mut smeter = -73.0;
        let none = crate::state::SMETER_NO_DATA_DBM;
        for pass in 0..2u64 {
            let at = |ms: u64| start + Duration::from_millis(pass * 10_000 + ms);
            assert_eq!((m.signal(0, -70.0), m.signal(1, -71.0)), (-70.0, -71.0), "pass {pass}");
            assert_eq!(m.signal(0, none), none, "pass {pass}: no transmission before it");
            m.step(true, &mut smeter, at(0));
            assert_eq!(m.signal(1, -72.0), -72.0, "pass {pass}: RX2 goes on during the over");
            m.step(true, &mut smeter, at(10));
            assert_eq!((m.signal(0, none), m.signal(1, none)), (none, none), "pass {pass}: none since the watts");
            m.step(false, &mut smeter, at(20));
            assert_eq!((m.signal(0, none), m.signal(1, none)), (none, none), "pass {pass}: still to come");
            assert_eq!(m.signal(0, -80.0), -80.0, "pass {pass}");
            assert_eq!((m.signal(0, none), m.signal(1, none)), (-80.0, none), "pass {pass}: a gap of RX1");
            assert_eq!((m.signal(1, -90.0), m.signal(1, -400.0), m.signal(0, none)), (-90.0, -90.0, -80.0), "pass {pass}: each its own");
            assert_eq!((m.signal(0, -85.0), m.signal(0, none)), (-85.0, -85.0), "pass {pass}: the last one");
            m.step(false, &mut smeter, at(1_011));
            assert_eq!((m.signal(0, none), m.signal(1, none)), (none, none), "pass {pass}: long after");
            m.step(true, &mut smeter, at(2_000));
            m.signal(0, -60.0);
            m.forget(&mut smeter);
            m.step(true, &mut smeter, at(2_010));
            m.step(false, &mut smeter, at(2_020));
            assert_eq!(m.signal(0, none), none, "pass {pass}: of the session before");
            m.forget(&mut smeter);
        }
    }

    /// Our own PTT goes before it, whichever came first, and leaves the value of the S-meter packet,
    /// which is then its power. A session that goes takes the Tune along.
    #[test]
    fn our_own_ptt_goes_before_a_tune_and_a_new_session_starts_without_one() {
        let now = Instant::now();
        let mut m = TuneMeter::default();
        let mut smeter = -73.0;
        for pass in 0..2 {
            m.power(50.0, now);
            assert!(m.step(false, &mut smeter, now));
            smeter = m.reading(80.0);
            assert_eq!(smeter, 50.0, "pass {pass}: the first packet of our own over, before the tick");
            assert!(m.step(true, &mut smeter, now), "pass {pass}: still watts");
            assert_eq!((smeter, m.watts()), (80.0, None), "pass {pass}: ours");
            m.power(50.0, now);
            assert!(m.step(true, &mut smeter, now));
            assert_eq!(smeter, 80.0, "pass {pass}: a late one changes nothing");
            assert!(!m.step(false, &mut smeter, now));
            smeter = m.reading(-73.0);
            m.power(50.0, now);
            m.step(false, &mut smeter, now);
            m.forget(&mut smeter);
            assert_eq!((smeter, m.watts()), (-73.0, None), "pass {pass}: the session gone");
            assert!(!m.step(false, &mut smeter, now));
        }
    }
}
