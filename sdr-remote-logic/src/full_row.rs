// SPDX-License-Identifier: GPL-2.0-or-later
//! Whether a receiver's full-band row is of now: the one rule for every place that lays it under
//! something - the desktop's plot while tuning, the VRX waterfall's backdrop, and a panel's
//! waterfall on the desktop and on the phone.

use std::time::Duration;

/// How long a full-band row stays of now after its last packet. The server sends it on a 50 ms
/// tick, so 2 s is many packets missed.
pub const ROW_FRESH: Duration = Duration::from_secs(2);

/// Whether a receiver's full-band row is of now.
/// Switched on is not enough: the server sends a receiver's row only while that receiver's
/// spectrum or VRX window is open as well, and a front-end keeps the last row it got. A row that
/// no longer comes kept its old centre, on another band perhaps, and after a lost session that
/// centre passed for a measurement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RowLive {
    /// The full-band spectrum is switched on.
    pub switched_on: bool,
    /// How long ago the last row of this receiver came (None: none yet).
    pub age: Option<Duration>,
}

impl RowLive {
    pub fn live(self) -> bool {
        self.switched_on && matches!(self.age, Some(a) if a < ROW_FRESH)
    }
}

#[cfg(test)]
mod tests {
    use super::RowLive;
    use std::time::Duration;

    /// A row counts while it comes and is switched on.
    #[test]
    fn a_row_counts_only_while_it_still_comes() {
        let l = |switched_on, age: Option<u64>| RowLive { switched_on, age: age.map(Duration::from_millis) }.live();
        assert!(l(true, Some(100)), "a row of now");
        assert!(!l(true, Some(5_000)), "a row that stopped coming");
        assert!(!l(true, None), "no row yet");
        assert!(!l(false, Some(100)), "switched off");
        assert!(!l(true, Some(2_000)), "the edge is not of now");
    }
}
