// SPDX-License-Identifier: GPL-2.0-or-later
//! The server's report as it comes in, in numbered parts.
//!
//! A part carries its number and how many there are, and not which transfer it is of.
//! Parts travel on QUIC streams, which repeat until they arrive, so on a slow line those
//! of an earlier ask may still come in during the next one. The server therefore never
//! gives two reports in a row the same number of parts, and here each number of parts is
//! a transfer of its own: what stayed behind of the old one cannot fill a gap in the new
//! one, and cannot push it aside either.

use sdr_remote_core::diagnose::{SERVER_REPORT_MAX_PARTS, SERVER_REPORT_WAIT};
use std::time::Instant;

/// Transfers kept beside each other. More than two at a time is not a report any more.
const MAX_TRANSFERS: usize = 4;

#[derive(Default)]
pub struct ServerReport {
    transfers: Vec<Vec<Option<Vec<u8>>>>,
    /// Waiting for an answer until then. `None`: nothing was asked, and a part that comes
    /// in is of an ask that is over.
    deadline: Option<Instant>,
}

impl ServerReport {
    /// Asked now: what came in for an earlier ask is gone.
    pub fn ask(&mut self, now: Instant) {
        self.transfers.clear();
        self.deadline = Some(now + SERVER_REPORT_WAIT);
    }

    /// Nothing is waited for any more.
    pub fn forget(&mut self) {
        *self = Self::default();
    }

    /// One part. The whole report when it was the last one missing.
    pub fn take(&mut self, part: u16, parts: u16, bytes: Vec<u8>, now: Instant) -> Option<Vec<u8>> {
        let total = parts as usize;
        self.deadline?;
        if total == 0 || total > SERVER_REPORT_MAX_PARTS || part >= parts {
            return None;
        }
        let at = match self.transfers.iter().position(|t| t.len() == total) {
            Some(at) => at,
            None => {
                if self.transfers.len() == MAX_TRANSFERS {
                    self.transfers.remove(0);
                }
                self.transfers.push(vec![None; total]);
                // The server builds the report before it sends: the wait for the parts
                // starts at the first one. Once, so that stragglers cannot stretch it.
                if self.transfers.len() == 1 {
                    self.deadline = Some(now + SERVER_REPORT_WAIT);
                }
                self.transfers.len() - 1
            }
        };
        self.transfers[at][part as usize] = Some(bytes);
        if self.transfers[at].iter().any(Option::is_none) {
            return None;
        }
        let whole = self.transfers[at].iter().flatten().flatten().copied().collect();
        self.forget();
        Some(whole)
    }

    /// The wait is over: how many parts came in and how many there were, of the transfer
    /// that got furthest (0 of 0 when nothing came). Said once.
    pub fn overdue(&mut self, now: Instant) -> Option<(u16, u16)> {
        if now < self.deadline? {
            return None;
        }
        let said = self
            .transfers
            .iter()
            .map(|t| (t.iter().filter(|p| p.is_some()).count() as u16, t.len() as u16))
            .max()
            .unwrap_or((0, 0));
        self.forget();
        Some(said)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn asked() -> (ServerReport, Instant) {
        let now = Instant::now();
        let mut r = ServerReport::default();
        r.ask(now);
        (r, now)
    }

    #[test]
    fn a_report_comes_back_whole_in_any_order_and_twice() {
        let (mut r, now) = asked();
        for _ in 0..2 {
            assert_eq!(r.take(2, 3, b"c".to_vec(), now), None);
            assert_eq!(r.take(0, 3, b"a".to_vec(), now), None);
            assert_eq!(r.take(0, 3, b"a".to_vec(), now), None, "the same part again");
            assert_eq!(r.take(1, 3, b"b".to_vec(), now), Some(b"abc".to_vec()));
            assert_eq!(r.overdue(now + SERVER_REPORT_WAIT * 2), None, "done: nothing is overdue");
            r.ask(now);
        }
    }

    /// The parts of an earlier ask, still coming in during this one: they neither fill
    /// this one's gaps nor throw away what it has.
    #[test]
    fn the_rest_of_an_earlier_transfer_does_not_mix() {
        let (mut r, now) = asked();
        assert_eq!(r.take(0, 3, b"1".to_vec(), now), None);
        r.ask(now);
        assert_eq!(r.take(1, 3, b"old".to_vec(), now), None);
        assert_eq!(r.take(0, 4, b"n0".to_vec(), now), None);
        assert_eq!(r.take(2, 3, b"old".to_vec(), now), None);
        assert_eq!(r.take(1, 4, b"n1".to_vec(), now), None);
        assert_eq!(r.take(3, 4, b"n3".to_vec(), now), None);
        assert_eq!(r.take(2, 4, b"n2".to_vec(), now), Some(b"n0n1n2n3".to_vec()));
    }

    /// A straggler after the wait is over starts nothing: no second report of failure.
    #[test]
    fn a_part_nobody_waits_for_is_dropped() {
        let (mut r, now) = asked();
        r.take(0, 2, b"a".to_vec(), now);
        let late = now + SERVER_REPORT_WAIT + Duration::from_millis(1);
        assert_eq!(r.overdue(late), Some((1, 2)));
        assert_eq!(r.overdue(late), None, "said once");
        assert_eq!(r.take(0, 2, b"a".to_vec(), late), None);
        assert_eq!(r.take(1, 2, b"b".to_vec(), late), None, "not put together either");
        assert_eq!(r.overdue(late + SERVER_REPORT_WAIT * 2), None);
        let mut never = ServerReport::default();
        assert_eq!(never.take(0, 1, b"a".to_vec(), now), None, "nothing was asked");
    }

    /// The wait starts again at the first part, and stragglers do not stretch it. What
    /// is said is the transfer that got furthest; nothing at all is 0 of 0.
    #[test]
    fn the_wait_ends() {
        let (mut r, now) = asked();
        let first = now + SERVER_REPORT_WAIT - Duration::from_secs(1);
        assert_eq!(r.overdue(first), None);
        r.take(0, 5, b"a".to_vec(), first);
        r.take(1, 5, b"a".to_vec(), first);
        let later = first + SERVER_REPORT_WAIT - Duration::from_secs(1);
        r.take(0, 9, b"a".to_vec(), later);
        assert_eq!(r.overdue(later), None);
        assert_eq!(r.overdue(first + SERVER_REPORT_WAIT), Some((2, 5)));
        let (mut silent, now) = asked();
        assert_eq!(silent.overdue(now + SERVER_REPORT_WAIT), Some((0, 0)));
    }

    /// Nonsense is refused rather than allocated on, and transfers do not pile up.
    #[test]
    fn nonsense_is_refused() {
        let (mut r, now) = asked();
        assert_eq!(r.take(0, 0, vec![], now), None);
        assert_eq!(r.take(0, SERVER_REPORT_MAX_PARTS as u16 + 1, vec![], now), None);
        assert_eq!(r.take(3, 3, vec![], now), None);
        assert!(r.transfers.is_empty());
        for total in 2..20 {
            r.take(0, total, vec![], now);
        }
        assert_eq!(r.transfers.len(), MAX_TRANSFERS);
    }
}
