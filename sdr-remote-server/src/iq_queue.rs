// SPDX-License-Identifier: GPL-2.0-or-later
//! The queue of TCI IQ from the reader to the IQ consumer (VRX and the DDC
//! spectrum), one per receiver (2.14.4-dev build 8).
//!
//! It is bounded in time, not in messages. The radio software decides how big
//! an IQ message is: hpsdr-rs sends at most 256 pairs, so the 32 messages the
//! queue held until build 8 were 21 ms at 384 kHz, and every step of the
//! consumer longer than that (a 131072-point FFT, a lock) dropped IQ - about
//! two messages a second on a Pi with three cores idle (field, 2026-12-06).
//! Now a message is refused only when the queue already holds `IQ_QUEUE_MS` of
//! samples at the message's own rate, whatever the message size.
//!
//! The consumer also notes how long each step takes and how full the queue
//! got, said every ten seconds (`IqConsumerStats`).

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use tokio::sync::mpsc;

/// How much IQ the queue holds before it refuses a message, in ms at the
/// stream's rate.
pub const IQ_QUEUE_MS: u64 = 200;
/// A ceiling on messages, far above `IQ_QUEUE_MS` of 256-pair messages at the
/// highest rate (1536 kHz: 1200 messages), so time is what bounds the queue.
const IQ_QUEUE_MESSAGES: usize = 4096;
/// The rate assumed for a message that names none.
const IQ_RATE_FALLBACK: u32 = 48_000;

/// One IQ message: the stream's rate and its I/Q pairs.
pub type IqMessage = (u32, Vec<(f32, f32)>);

/// Why a message was not queued; said in the reader's log line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IqRefusal {
    /// `IQ_QUEUE_MS` of samples wait already.
    Time,
    /// The message ceiling is reached.
    Messages,
    /// The consumer is gone.
    Closed,
}

impl std::fmt::Display for IqRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            IqRefusal::Time => write!(f, "queue full: {} ms waiting", IQ_QUEUE_MS),
            IqRefusal::Messages => write!(f, "queue full: {} messages waiting", IQ_QUEUE_MESSAGES),
            IqRefusal::Closed => write!(f, "the receive loop is gone"),
        }
    }
}

/// The pairs `IQ_QUEUE_MS` holds at `rate`.
pub fn queue_pairs(rate: u32) -> usize {
    let rate = if rate > 0 { rate } else { IQ_RATE_FALLBACK };
    (rate as u64 * IQ_QUEUE_MS / 1000) as usize
}

/// The reader's end.
#[derive(Clone)]
pub struct IqSender {
    tx: mpsc::Sender<IqMessage>,
    queued: Arc<AtomicUsize>,
}

/// The consumer's end.
pub struct IqReceiver {
    rx: mpsc::Receiver<IqMessage>,
    queued: Arc<AtomicUsize>,
    most: usize,
}

/// A queue for one receiver.
pub fn iq_queue() -> (IqSender, IqReceiver) {
    let (tx, rx) = mpsc::channel(IQ_QUEUE_MESSAGES);
    let queued = Arc::new(AtomicUsize::new(0));
    (IqSender { tx, queued: queued.clone() }, IqReceiver { rx, queued, most: 0 })
}

impl IqSender {
    /// Queue a message, or say why not: the consumer is gone, the queue holds
    /// `IQ_QUEUE_MS` already, or its message ceiling is reached. Gone is asked
    /// first: a consumer that went with messages still queued leaves them
    /// counted, and the reason would otherwise say "full" for ever.
    pub fn try_send(&self, rate: u32, pairs: Vec<(f32, f32)>) -> Result<(), IqRefusal> {
        if self.tx.is_closed() {
            return Err(IqRefusal::Closed);
        }
        let n = pairs.len();
        let before = self.queued.fetch_add(n, Ordering::AcqRel);
        if before + n > queue_pairs(rate) {
            self.queued.fetch_sub(n, Ordering::AcqRel);
            return Err(IqRefusal::Time);
        }
        match self.tx.try_send((rate, pairs)) {
            Ok(()) => Ok(()),
            Err(e) => {
                self.queued.fetch_sub(n, Ordering::AcqRel);
                Err(match e {
                    mpsc::error::TrySendError::Full(_) => IqRefusal::Messages,
                    mpsc::error::TrySendError::Closed(_) => IqRefusal::Closed,
                })
            }
        }
    }
}

impl IqReceiver {
    /// The next message; the pairs still waiting before it was taken count
    /// towards the most queued.
    pub async fn recv(&mut self) -> Option<IqMessage> {
        let m = self.rx.recv().await?;
        let before = self.queued.fetch_sub(m.1.len(), Ordering::AcqRel);
        self.most = self.most.max(before);
        Some(m)
    }

    /// The most pairs that waited since the last call, the queue as it stands
    /// now included (what came in during the last step is not taken yet), and
    /// start again.
    pub fn take_most(&mut self) -> usize {
        let now = self.queued.load(Ordering::Acquire);
        std::mem::take(&mut self.most).max(now)
    }
}

/// What the consumer says every ten seconds per receiver.
pub struct IqConsumerStats {
    since: Instant,
    messages: [u64; 2],
    longest_step: [Duration; 2],
    rate: [u32; 2],
}

/// How often `IqConsumerStats` speaks.
const STATS_EVERY: Duration = Duration::from_secs(10);

impl IqConsumerStats {
    pub fn new(now: Instant) -> Self {
        IqConsumerStats { since: now, messages: [0; 2], longest_step: [Duration::ZERO; 2], rate: [0; 2] }
    }

    /// One message of receiver `rx` (0 or 1) handled in `step`, at `rate`.
    pub fn step(&mut self, rx: usize, rate: u32, step: Duration) {
        let rx = rx.min(1);
        self.messages[rx] += 1;
        self.longest_step[rx] = self.longest_step[rx].max(step);
        self.rate[rx] = rate;
    }

    /// Whether the ten seconds are over, so the caller takes the queues' most
    /// only then.
    pub fn due(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.since) >= STATS_EVERY
    }

    /// The lines for the last ten seconds, once they are over: per receiver
    /// that had messages, with the most its queue held (`most`, in pairs).
    pub fn lines(&mut self, now: Instant, most: [usize; 2]) -> Vec<String> {
        if !self.due(now) {
            return Vec::new();
        }
        let mut out = Vec::new();
        for rx in 0..2 {
            if self.messages[rx] == 0 {
                continue;
            }
            let rate = if self.rate[rx] > 0 { self.rate[rx] } else { IQ_RATE_FALLBACK };
            out.push(format!(
                "TCI RX{} IQ consumer (10 s): {} messages at {} kHz, longest step {} ms, most queued {} ms of {}",
                rx + 1,
                self.messages[rx],
                rate / 1000,
                self.longest_step[rx].as_millis(),
                most[rx] as u64 * 1000 / rate as u64,
                IQ_QUEUE_MS
            ));
        }
        *self = IqConsumerStats::new(now);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The queue holds 200 ms at the stream's rate, whatever the message size:
    /// hpsdr-rs's 256-pair messages at 384 kHz until 300 of them, where 32 used
    /// to be the limit; taking one makes room for one.
    #[tokio::test]
    async fn the_queue_is_bounded_in_time_not_in_messages() {
        let (tx, mut rx) = iq_queue();
        let rate = 384_000;
        let msg = || vec![(0.0f32, 0.0f32); 256];
        let fits = queue_pairs(rate) / 256;
        assert_eq!(fits, 300, "200 ms at 384 kHz in 256-pair messages");
        for i in 0..fits {
            assert!(tx.try_send(rate, msg()).is_ok(), "message {i} fits");
        }
        assert_eq!(tx.try_send(rate, msg()), Err(IqRefusal::Time));
        assert_eq!(IqRefusal::Time.to_string(), format!("queue full: {} ms waiting", IQ_QUEUE_MS));
        // Each reason its own text: a swap would put the wrong one in the log.
        assert_eq!(IqRefusal::Messages.to_string(), format!("queue full: {} messages waiting", IQ_QUEUE_MESSAGES));
        assert_eq!(IqRefusal::Closed.to_string(), "the receive loop is gone");
        let (r, pairs) = rx.recv().await.unwrap();
        assert_eq!((r, pairs.len()), (rate, 256));
        assert!(tx.try_send(rate, msg()).is_ok(), "one taken, one fits again");
        assert_eq!(rx.take_most(), queue_pairs(rate), "it was full when the first was taken");
        assert_eq!(rx.take_most(), queue_pairs(rate), "it starts again from what waits now, still full");
        for _ in 0..queue_pairs(rate) / 256 {
            rx.recv().await.unwrap();
        }
        assert_eq!(rx.take_most(), queue_pairs(rate), "full when the draining began");
        assert_eq!(rx.take_most(), 0, "emptied, it starts again at nothing");
    }

    /// At a lower rate the same 200 ms is fewer pairs; a large message counts
    /// by its pairs.
    #[test]
    fn the_bound_follows_the_rate_and_the_message_size() {
        assert_eq!(queue_pairs(192_000), 38_400);
        assert_eq!(queue_pairs(0), queue_pairs(48_000), "no rate: the fallback");
        let (tx, _rx) = iq_queue();
        assert!(tx.try_send(192_000, vec![(0.0, 0.0); 38_400]).is_ok());
        assert_eq!(tx.try_send(192_000, vec![(0.0, 0.0); 1]), Err(IqRefusal::Time));
    }

    /// A refused message leaves the count as it was, and a gone consumer says so.
    #[test]
    fn a_refused_message_does_not_count() {
        let (tx, rx) = iq_queue();
        assert!(tx.try_send(48_000, vec![(0.0, 0.0); 9_600]).is_ok());
        assert!(tx.try_send(48_000, vec![(0.0, 0.0); 1]).is_err());
        assert_eq!(tx.queued.load(Ordering::Acquire), 9_600);
        drop(rx);
        let (tx2, rx2) = iq_queue();
        drop(rx2);
        assert_eq!(tx2.try_send(48_000, vec![(0.0, 0.0); 1]), Err(IqRefusal::Closed));
        assert_eq!(tx2.queued.load(Ordering::Acquire), 0);
    }

    /// A consumer that went with messages still queued: the reason says it is
    /// gone, not that the queue is full (which it still counts as).
    #[test]
    fn a_consumer_that_went_with_messages_queued_is_said_to_be_gone() {
        let (tx, rx) = iq_queue();
        assert!(tx.try_send(48_000, vec![(0.0, 0.0); 9_600]).is_ok());
        drop(rx);
        assert_eq!(tx.try_send(48_000, vec![(0.0, 0.0); 1]), Err(IqRefusal::Closed));
    }

    /// What came in while the last step ran counts in this window, not the next.
    #[tokio::test]
    async fn the_most_queued_includes_what_waits_now() {
        let (tx, mut rx) = iq_queue();
        assert!(tx.try_send(48_000, vec![(0.0, 0.0); 100]).is_ok());
        rx.recv().await.unwrap();
        for _ in 0..10 {
            assert!(tx.try_send(48_000, vec![(0.0, 0.0); 100]).is_ok());
        }
        assert_eq!(rx.take_most(), 1_000, "the ten waiting now, not the one taken");
    }

    /// Every ten seconds a line per receiver that had messages, with its
    /// longest step and its fullest queue in ms; then it starts again.
    #[test]
    fn the_consumer_says_its_longest_step_and_fullest_queue() {
        let t0 = Instant::now();
        let mut s = IqConsumerStats::new(t0);
        s.step(0, 384_000, Duration::from_millis(3));
        s.step(0, 384_000, Duration::from_millis(17));
        assert!(s.lines(t0 + Duration::from_secs(9), [0, 0]).is_empty(), "not yet");
        let lines = s.lines(t0 + Duration::from_secs(10), [3_840, 0]);
        assert_eq!(lines, vec![
            "TCI RX1 IQ consumer (10 s): 2 messages at 384 kHz, longest step 17 ms, most queued 10 ms of 200".to_string()
        ]);
        assert!(s.lines(t0 + Duration::from_secs(21), [0, 0]).is_empty(), "nothing since");
    }
}
