// SPDX-License-Identifier: GPL-2.0-or-later
//! A bounded queue that loses something says so (2.14.4-dev build 10).
//!
//! Two pieces, one subject:
//!
//! - `CountedTx`: a sender that counts what found no room and says it, the
//!   first and every hundredth, with the reason (a full queue is a loop that
//!   fell behind, a closed one a loop that is gone). For queues fed from a
//!   task, where a log line costs nothing that matters.
//! - `QuietTx` and `QuietRx`: the same count for a sender in an audio
//!   callback, which must not write to the log (a lock, a file). The callback
//!   only counts; the receiving loop says it. A queue whose receiver is gone
//!   is not counted: that is a shutdown, not a loss.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;

use log::warn;
use tokio::sync::mpsc;
use tokio::sync::mpsc::error::TrySendError;

/// The first loss and every hundredth after it are said.
const SAY_EVERY: u64 = 100;

/// Whether the `n`th loss is one to say.
pub(crate) fn to_say(n: u64) -> bool {
    n == 1 || n % SAY_EVERY == 0
}

/// Why a send found no room: `gone` names the receiver that is not there.
pub(crate) fn reason<T>(e: &TrySendError<T>, gone: &'static str) -> &'static str {
    match e {
        TrySendError::Full(_) => "queue full",
        TrySendError::Closed(_) => gone,
    }
}

/// A sender that counts and says what it could not deliver.
pub(crate) struct CountedTx<T> {
    tx: mpsc::Sender<T>,
    dropped: AtomicU64,
    /// Whether the last refusal was a gone receiver: a change of reason is
    /// another fault and is said whatever the count.
    last_gone: AtomicBool,
    /// What is lost, as the line names it ("Radio 1 TX packet").
    what: String,
    /// The receiver, as the reason names it when it is gone.
    gone: &'static str,
    /// What the loss does.
    hole: &'static str,
}

impl<T> CountedTx<T> {
    pub(crate) fn new(tx: mpsc::Sender<T>, what: impl Into<String>, gone: &'static str, hole: &'static str) -> Self {
        Self { tx, dropped: AtomicU64::new(0), last_gone: AtomicBool::new(false), what: what.into(), gone, hole }
    }

    /// Send without waiting; `false` when it found no room, counted and said.
    pub(crate) fn try_send(&self, value: T) -> bool {
        match self.tx.try_send(value) {
            Ok(()) => true,
            Err(e) => {
                if let Some(line) = self.refused(&e) {
                    warn!("{line}");
                }
                false
            }
        }
    }

    /// Count a refusal; the line to say when it is the first or a hundredth,
    /// or the first with another reason (a receiver gone after a full queue).
    fn refused(&self, e: &TrySendError<T>) -> Option<String> {
        let n = self.dropped.fetch_add(1, Ordering::Relaxed) + 1;
        let gone = matches!(e, TrySendError::Closed(_));
        let changed = self.last_gone.swap(gone, Ordering::Relaxed) != gone;
        (to_say(n) || changed).then(|| format!("{} dropped ({}): {} so far; {}", self.what, reason(e, self.gone), n, self.hole))
    }

    /// The sender itself, for a message that waits for room instead (one that
    /// must not be lost, such as the last one on a connection's way out).
    pub(crate) fn sender(&self) -> &mpsc::Sender<T> {
        &self.tx
    }

    #[cfg(test)]
    fn dropped(&self) -> u64 {
        self.dropped.load(Ordering::Relaxed)
    }
}

/// A queue for an audio callback: `QuietTx` counts a full queue and says
/// nothing; `QuietRx` says it.
pub(crate) fn quiet_channel<T>(capacity: usize) -> (QuietTx<T>, QuietRx<T>) {
    let (tx, rx) = mpsc::channel(capacity);
    let full = Arc::new(AtomicU64::new(0));
    (QuietTx { tx, full: full.clone() }, QuietRx { rx, full, said: 0 })
}

/// The sending side, for an audio callback: no log line, no lock.
pub struct QuietTx<T> {
    tx: mpsc::Sender<T>,
    full: Arc<AtomicU64>,
}

impl<T> Clone for QuietTx<T> {
    fn clone(&self) -> Self {
        Self { tx: self.tx.clone(), full: self.full.clone() }
    }
}

impl<T> QuietTx<T> {
    /// Send without waiting. A full queue is counted; a queue whose receiver
    /// is gone is not (a shutdown).
    pub(crate) fn try_send(&self, value: T) {
        if let Err(TrySendError::Full(_)) = self.tx.try_send(value) {
            self.full.fetch_add(1, Ordering::Relaxed);
        }
    }
}

/// The receiving side: it also says what the sender counted.
pub struct QuietRx<T> {
    rx: mpsc::Receiver<T>,
    full: Arc<AtomicU64>,
    /// The count the last line said.
    said: u64,
}

impl<T> QuietRx<T> {
    pub(crate) async fn recv(&mut self) -> Option<T> {
        self.rx.recv().await
    }

    /// How many messages the queue holds.
    pub(crate) fn capacity(&self) -> usize {
        self.rx.max_capacity()
    }

    /// The count of messages that found the queue full, when it passed the
    /// first or a hundredth since the last time it was said; else `None`.
    pub(crate) fn full_to_say(&mut self) -> Option<u64> {
        let n = self.full.load(Ordering::Relaxed);
        let say = n > self.said && (self.said == 0 || n / SAY_EVERY > self.said / SAY_EVERY);
        if say {
            self.said = n;
            Some(n)
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A full queue and a gone receiver are both counted and named apart.
    #[test]
    fn a_counted_sender_counts_and_names_the_reason() {
        let (tx, rx) = mpsc::channel::<u8>(1);
        let tx = CountedTx::new(tx, "test", "the loop is gone", "nothing");
        assert!(tx.try_send(1));
        assert!(!tx.try_send(2));
        assert_eq!(tx.dropped(), 1);
        drop(rx);
        assert!(!tx.try_send(3));
        assert_eq!(tx.dropped(), 2);
    }

    /// The line a refusal says: the first and every hundredth, each with its
    /// own reason, in the one form every counted queue uses.
    #[test]
    fn a_refusal_says_its_line_with_its_reason() {
        let (t, r) = mpsc::channel::<u8>(1);
        t.try_send(0).unwrap();
        let tx = CountedTx::new(t.clone(), "Radio 1 TX packet", "the radio's TX task is gone", "a hole");
        let full = t.try_send(1).unwrap_err();
        let lines: Vec<(u64, String)> = (1..=150).filter_map(|n| tx.refused(&full).map(|l| (n, l))).collect();
        assert_eq!(
            lines,
            vec![
                (1, "Radio 1 TX packet dropped (queue full): 1 so far; a hole".to_string()),
                (100, "Radio 1 TX packet dropped (queue full): 100 so far; a hole".to_string()),
            ]
        );
        drop(r);
        let gone = t.try_send(1).unwrap_err();
        let lines: Vec<String> = (151..=200).filter_map(|_| tx.refused(&gone)).collect();
        assert_eq!(
            lines,
            vec![
                "Radio 1 TX packet dropped (the radio's TX task is gone): 151 so far; a hole".to_string(),
                "Radio 1 TX packet dropped (the radio's TX task is gone): 200 so far; a hole".to_string(),
            ],
            "the first with the other reason at once, not at the next hundredth"
        );
        let (t, r) = mpsc::channel::<u8>(1);
        t.try_send(0).unwrap();
        assert_eq!(reason(&t.try_send(1).unwrap_err(), "gone"), "queue full");
        drop(r);
        assert_eq!(reason(&t.try_send(1).unwrap_err(), "gone"), "gone");
    }

    /// The first loss and every hundredth are said, not the ones between.
    #[test]
    fn the_first_and_every_hundredth_are_said() {
        let said: Vec<u64> = (1..=250).filter(|&n| to_say(n)).collect();
        assert_eq!(said, vec![1, 100, 200]);
    }

    /// The callback's side counts a full queue only; the receiver says the
    /// count at the first and when it passes a hundredth, also when the count
    /// jumps past it between two looks.
    #[test]
    fn a_quiet_queue_counts_full_not_gone_and_the_receiver_says_it() {
        let (tx, mut rx) = quiet_channel::<u8>(1);
        assert_eq!(rx.capacity(), 1);
        assert_eq!(rx.full_to_say(), None, "nothing lost, nothing said");
        tx.try_send(0);
        tx.try_send(1);
        assert_eq!(rx.full_to_say(), Some(1));
        assert_eq!(rx.full_to_say(), None, "said once");
        for _ in 0..98 {
            tx.try_send(2);
        }
        assert_eq!(rx.full_to_say(), None, "99 so far: not a hundredth yet");
        for _ in 0..5 {
            tx.try_send(3);
        }
        assert_eq!(rx.full_to_say(), Some(104), "passed 100 between two looks");
        // A gone receiver is a shutdown: not counted.
        let (tx2, rx2) = quiet_channel::<u8>(1);
        drop(rx2);
        tx2.try_send(0);
        assert_eq!(tx2.full.load(Ordering::Relaxed), 0);
    }

}
