// SPDX-License-Identifier: GPL-2.0-or-later

//! What was set here and may not be what the server says yet: a frequency, the power of the radio
//! software. What the server says meanwhile may still be the old value and is not taken, or the
//! display would jump back.

use std::time::{Duration, Instant};

/// How long the server's other frequency is left alone: in whole seconds, so up to the fourth.
const HELD_SECS: u64 = 3;

/// The frequency set here, until the server confirms it or stays silent about it too long. One for
/// RX1 and one for RX2; both belong to the session (`session_lost!` in the engine).
#[derive(Default)]
pub(crate) struct OwnFrequency(Option<(u64, Instant)>);

impl OwnFrequency {
    pub(crate) fn set(&mut self, hz: u64, now: Instant) {
        self.0 = Some((hz, now));
    }

    /// Whether the frequency the server says now is to be taken over.
    pub(crate) fn takes(&mut self, server_hz: u64, now: Instant) -> bool {
        let still_ours = self.0.is_some_and(|(hz, at)| hz != server_hz && now.duration_since(at).as_secs() <= HELD_SECS);
        if !still_ours {
            self.0 = None;
        }
        !still_ours
    }
}

/// How long after a power command from here the server's power state is left alone: a shutdown
/// takes that long, and meanwhile the server still says it is on.
const POWER_HELD: Duration = Duration::from_secs(5);

/// The power command given here, while the server may still say the state before it. Of the session
/// too.
#[derive(Default)]
pub(crate) struct OwnPower(Option<Instant>);

impl OwnPower {
    pub(crate) fn set(&mut self, now: Instant) {
        self.0 = Some(now);
    }

    /// Whether the power state the server says now is to be taken over.
    pub(crate) fn takes(&self, now: Instant) -> bool {
        self.0.map_or(true, |at| now.duration_since(at) >= POWER_HELD)
    }
}

#[cfg(test)]
mod tests {
    use super::{OwnFrequency, OwnPower};
    use std::time::{Duration, Instant};

    /// The server's frequency is taken with nothing set here, once it confirms ours, and when it
    /// keeps saying another for too long; not in between. Twice, as the second goes on from the first.
    #[test]
    fn the_servers_frequency_waits_for_ours() {
        let start = Instant::now();
        let after = |ms| start + Duration::from_millis(ms);
        let mut own = OwnFrequency::default();
        for round in 0..2u64 {
            let t = round * 20_000;
            assert!(own.takes(7_000_000, after(t)), "nothing set here");
            own.set(7_100_000, after(t));
            assert!(!own.takes(7_000_000, after(t + 100)), "the old one, still under way");
            assert!(own.takes(7_100_000, after(t + 200)), "confirmed");
            assert!(own.takes(7_200_000, after(t + 300)), "and after that any");
            own.set(7_300_000, after(t + 400));
            assert!(!own.takes(7_200_000, after(t + 4_399)));
            assert!(own.takes(7_200_000, after(t + 4_400)), "never confirmed");
            assert!(own.takes(7_250_000, after(t + 4_500)));
        }
    }

    /// The server's power state is not taken for five seconds after a command from here, and is
    /// after them, also when nothing confirmed it. Twice, the second command within the first's time.
    #[test]
    fn the_servers_power_waits_for_our_command() {
        let start = Instant::now();
        let after = |ms| start + Duration::from_millis(ms);
        let mut own = OwnPower::default();
        assert!(own.takes(after(0)), "nothing set here");
        for t in [0, 3_000] {
            own.set(after(t));
            assert!(!own.takes(after(t)));
            assert!(!own.takes(after(t + 4_999)));
        }
        assert!(own.takes(after(8_000)));
        assert!(own.takes(after(60_000)));
    }
}
