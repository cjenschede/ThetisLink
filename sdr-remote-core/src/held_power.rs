// SPDX-License-Identifier: GPL-2.0-or-later
//! The power of an amplifier as a number to read: the highest of the last seconds, one rule for every
//! screen (the server's windows, the desktop and the phone). What decides on the power (a tuner that
//! may not move while it is there) reads the power itself.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// How long a power stays in sight.
pub const HOLD_POWER_FOR: Duration = Duration::from_secs(3);

/// The powers that can still be the highest, falling, each with when it was last there.
#[derive(Clone, Debug, Default)]
pub struct HeldPower(VecDeque<(u16, Instant)>);

impl HeldPower {
    /// One tick: the power is `watts` now. The highest of the last `HOLD_POWER_FOR`.
    pub fn take(&mut self, watts: u16, now: Instant) -> u16 {
        while self.0.back().is_some_and(|(w, _)| *w <= watts) {
            self.0.pop_back();
        }
        self.0.push_back((watts, now));
        while self.0.front().is_some_and(|(_, at)| now.saturating_duration_since(*at) > HOLD_POWER_FOR) {
            self.0.pop_front();
        }
        self.0.front().map_or(0, |(w, _)| *w)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A peak stays for its time and then the next highest comes, not the power of that moment; a
    /// higher one shows at once. Twice.
    #[test]
    fn the_highest_power_of_the_last_seconds_shows() {
        let start = Instant::now();
        let mut p = HeldPower::default();
        for pass in 0..2u64 {
            let mut take = |ms: u64, w: u16| {
                p.take(w, start + Duration::from_millis(pass * 20_000 + ms))
            };
            assert_eq!(take(0, 300), 300, "pass {pass}");
            assert_eq!(take(100, 900), 900, "pass {pass}: at once");
            assert_eq!(take(1_000, 600), 900, "pass {pass}");
            assert_eq!(take(1_100, 50), 900, "pass {pass}");
            assert_eq!(take(3_100, 50), 900, "pass {pass}: three seconds");
            assert_eq!(take(3_101, 50), 600, "pass {pass}: the next highest, not the 50 of now");
            assert_eq!(take(4_001, 700), 700, "pass {pass}");
            assert_eq!(take(4_100, 0), 700, "pass {pass}");
            assert_eq!(take(7_002, 0), 0, "pass {pass}: the end");
            // A power reached again holds from the last time, not the first.
            assert_eq!(take(8_000, 600), 600, "pass {pass}");
            assert_eq!(take(9_000, 600), 600, "pass {pass}");
            assert_eq!(take(9_900, 600), 600, "pass {pass}");
            assert_eq!(take(10_100, 100), 600, "pass {pass}: held from its last time");
            assert_eq!(take(12_900, 100), 600, "pass {pass}: three seconds after it");
            assert_eq!(take(12_901, 100), 100, "pass {pass}: then the power of now");
        }
        for tick in 0..100 {
            p.take(400, start + Duration::from_secs(60) + Duration::from_millis(tick));
        }
        assert_eq!(p.0.len(), 1, "a steady power is kept once");
    }
}
