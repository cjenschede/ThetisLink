// SPDX-License-Identifier: GPL-2.0-or-later
//! Port B of the Amplitec and the radio on it, in one place. Port A is always the SDR; port B is
//! RX2 of the SDR or one of the two Yaesu slots (`amplitec_b_radio`). The six antennas keep their
//! own settings whichever port is on them: a receive-only antenna is receive-only for a Yaesu on B
//! as it is for the SDR on A. The power cap stays on A, where the amplifiers are.
//!
//! What is decided here:
//! - which Yaesu, if any, is on B (`yaesu_slot_on_b`);
//! - whether that Yaesu may start to transmit on B's antenna (`yaesu_on_rx_only`, read through
//!   `YaesuState::tx_start_refusal`, so a voice PTT, a CW run and the radio's own tuner all ask it);
//! - the Tune key with a Yaesu on B (`TuneArm`): a press makes Tune wait for a PTT, and the PTT
//!   that comes decides the port. A Yaesu on B with a StockCorner on its antenna: the StockCorner
//!   is pressed, the radio goes to FM and the tune power, and it is keyed once the StockCorner
//!   answered (its own carrier does the tuning); once that tune is over and its PTT let go it goes
//!   back to its mode and power (`TuneArm::carrier_steps`, `crate::yaesu::tune_carrier`).
//!   The SDR with a StockCorner on A's antenna: the tune of today starts (amplifiers to standby,
//!   the carrier from the radio software) and that PTT does not transmit. Otherwise the radio
//!   transmits as always and the key shows that there is no tuner.

use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crate::session::TxTarget;

/// The setting as the file has it: anything else than a Yaesu slot is RX2.
pub fn b_radio_from_config(value: &str) -> u8 {
    match value.trim() {
        "1" => 1,
        "2" => 2,
        _ => 0,
    }
}

/// The Yaesu slot (0 or 1) on port B, if a Yaesu hangs there.
pub fn yaesu_slot_on_b(b_radio: u8) -> Option<usize> {
    match b_radio {
        1 => Some(0),
        2 => Some(1),
        _ => None,
    }
}

/// The transmitter of a Yaesu slot.
pub fn target_of_slot(slot: usize) -> TxTarget {
    if slot == 0 { TxTarget::Yaesu1 } else { TxTarget::Yaesu2 }
}

/// The antenna a port is on, when it is known: 0 is "not read yet" or "not connected".
pub fn antenna(switch: u8) -> Option<u8> {
    (1..=6).contains(&switch).then_some(switch)
}

/// The StockCorner on port B's antenna: B's own, with no fallback to the first (that is A's
/// choice). The one lookup of the network's packets (`b_tuner_for`) and of its tick.
pub fn tuner_on_b(amp: &crate::amplitec::AmplitecSwitch, tuners: &crate::tuner::Tuners) -> Option<std::sync::Arc<crate::tuner::TunerInstance>> {
    tuners.for_amplitec_pos(antenna(amp.status().switch_b)?)
}

/// The StockCorner a tune on A goes to: that of A's antenna, and none when A's antenna has none
/// (a tuner on another antenna is not in A's line). The first only without an Amplitec, or while
/// its position is not known or not an antenna. The one choice of the Tune key, the SDR's PTT, the tuner packet and its
/// `can_tune`; `switch_a` is the Amplitec's A position when there is one. A position already
/// checked by `antenna` is taken as well (the tick's): `antenna` checks, it does not convert.
pub fn tuner_for_a_tune(switch_a: Option<u8>, tuners: &crate::tuner::Tuners) -> Option<std::sync::Arc<crate::tuner::TunerInstance>> {
    match switch_a.and_then(antenna) {
        Some(p) => tuners.for_amplitec_pos(p),
        None => tuners.primary(),
    }
}

/// The slot of a Yaesu (`target_of_slot` backwards); none for the SDR.
pub fn slot_of_target(target: TxTarget) -> Option<usize> {
    match target {
        TxTarget::Yaesu1 => Some(0),
        TxTarget::Yaesu2 => Some(1),
        TxTarget::Thetis => None,
    }
}

/// Whether a PTT packet is one the arm may answer: a claim (`tx_intake::intake`), and not one of a
/// sender who does not hold a transmitter that is keyed for its holder (a second client's PTT must
/// not set up or press for a transmission that is another's). For the SDR `keyed` is "someone holds
/// it", so a bystander's PTT there starts no tune of A either.
pub fn the_arm_may_answer(arrival: crate::tx_intake::Arrival) -> bool {
    crate::tx_intake::intake(arrival) == crate::tx_intake::Intake::Claim && !(arrival.keyed && !arrival.from_holder)
}

/// The SDR's: a sender whose press the arm holds (it started the tune of A) is answered on, and
/// told no again (`TuneArm::sdr_claim`), also once another holds the SDR, for that press was told
/// it does not transmit until let go. Anyone else as `the_arm_may_answer`.
pub fn the_sdr_arm_may_answer(arrival: crate::tx_intake::Arrival, its_press_held: bool) -> bool {
    if its_press_held {
        crate::tx_intake::intake(arrival) == crate::tx_intake::Intake::Claim
    } else {
        the_arm_may_answer(arrival)
    }
}

/// Whether a Yaesu keeps the arm off its PTT: it may not start transmitting (`tx_start_refusal`), or
/// it says it transmits already, on its own microphone or a CW run (`reported_tx`; not `on_the_air`,
/// which our own key makes true). Then nothing is set over that transmission.
pub fn the_radio_keeps_the_arm_off(radio: &crate::yaesu::YaesuState) -> bool {
    radio.tx_start_refusal().is_some() || radio.reported_tx()
}

/// What the tuner's packet says beside its state (build 173): the key grey when A's antenna has no
/// StockCorner (`a_tuner`) and no tune of B's is shown; whose PTT shows "Tune": the Yaesu whose tune
/// is not over, else Thetis while A's StockCorner tunes (its carrier is the radio software's); and
/// where the key goes (build 195): by the SDR when A's antenna has one, by the Yaesu on B
/// (`b_tuner_slot`, its slot) when B's has one.
pub fn tuner_shows(a_tuner: bool, shows_b: bool, yaesu_tune: Option<TxTarget>, a_tunes: bool, b_tuner_slot: Option<usize>) -> sdr_remote_core::protocol::TunerShows {
    let tune_ptt = match yaesu_tune {
        Some(TxTarget::Yaesu1) => Some(1),
        Some(TxTarget::Yaesu2) => Some(2),
        Some(TxTarget::Thetis) | None if a_tunes && !shows_b => Some(0),
        Some(TxTarget::Thetis) | None => None,
    };
    let tune_at = sdr_remote_core::protocol::TuneAt { sdr: a_tuner, yaesu: b_tuner_slot.map(|s| s as u8 + 1) };
    sdr_remote_core::protocol::TunerShows { a_no_tuner: !a_tuner && !shows_b, tune_ptt, tune_at: Some(tune_at) }
}

/// What the tick does for a carrier step: let go the StockCorner in `tuner_slot`, or put back the
/// Yaesu in `yaesu_slot`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CarrierOrder {
    LetTuneGo { tuner_slot: usize },
    PutBack { yaesu_slot: usize },
    LetGo { yaesu_slot: usize },
}

/// The order for a carrier step: the tuner of its own start, the radio that tuned.
pub fn carrier_order(step: CarrierStep) -> Option<CarrierOrder> {
    match step {
        CarrierStep::Abort { tuner_slot, .. } => Some(CarrierOrder::LetTuneGo { tuner_slot }),
        CarrierStep::Restore(target) => slot_of_target(target).map(|yaesu_slot| CarrierOrder::PutBack { yaesu_slot }),
        CarrierStep::Release(target) => slot_of_target(target).map(|yaesu_slot| CarrierOrder::LetGo { yaesu_slot }),
    }
}

/// Whether the Yaesu in `slot` hangs on B and B is on an antenna marked receive-only. A position
/// that is not known (the Amplitec not connected, or not read yet) refuses nothing, as A does for
/// the SDR.
pub fn yaesu_on_rx_only(b_radio: u8, slot: usize, switch_b: u8, rx_only: &[bool; 6]) -> bool {
    yaesu_slot_on_b(b_radio) == Some(slot) && antenna(switch_b).is_some_and(|a| rx_only[(a - 1) as usize])
}

/// Why a Yaesu on B may not start to transmit (`YaesuState::tx_start_refusal`).
pub const RX_ONLY_REFUSAL: &str = "its antenna on Amplitec port B is receive-only";

/// How long a press on Tune waits for a PTT.
pub const ARMED_FOR: Duration = Duration::from_secs(10);
/// How long a Yaesu's PTT waits for the StockCorner to answer its press (measured 0.40 to 0.45 s,
/// 2026-12-27): after that the radio is keyed all the same. Below `HELD_FORGOTTEN_AFTER`, so a
/// wait that packets still come for ends here and not there.
pub const HOLD_AT_MOST: Duration = Duration::from_millis(1500);
/// How long the key shows "no tuner" after a PTT that found none.
pub const NO_TUNER_SHOWN_FOR: Duration = Duration::from_secs(3);
/// A wait for the answer, or the SDR's press that started a tune, that no packet came to end (the
/// link went): gone after this.
const HELD_FORGOTTEN_AFTER: Duration = Duration::from_secs(2);
/// A Yaesu set for its tune that is not keyed after its wait ended: put back no sooner than this,
/// for its key may still be on its way (the claim is not in the same step as the wait's end).
const CARRIER_GAP: Duration = Duration::from_secs(1);
/// A Yaesu set for its tune is put back after this whether its tune is over or not: the wait for a
/// PTT and the longest tune (30 s) with room. Never while it transmits: then at the first tick
/// it does not (its mode and power are not written over a transmission).
const CARRIER_AT_MOST: Duration = Duration::from_secs(45);
/// From a start sent until the tick may read its StockCorner tuning (`TuneArm::set_tuning`): a PTT
/// in between is refused as during the tune.
const TUNE_START_GRACE: Duration = Duration::from_secs(1);

/// What a caller of the Tune key asks (`NetworkService::tune_key`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TuneAsk {
    Press,
    Abort,
}

/// The Tune key for the server's own screen and its macros: what they ask goes to the network
/// loop, which presses it as a client's press, so there is one route. It reads the arm and the
/// StockCorners for a macro that waits for its tune.
#[derive(Clone)]
pub struct TuneKey {
    asks: tokio::sync::mpsc::UnboundedSender<TuneAsk>,
    arm: std::sync::Arc<TuneArm>,
    tuners: std::sync::Arc<crate::tuner::Tuners>,
}

impl TuneKey {
    pub fn new(asks: tokio::sync::mpsc::UnboundedSender<TuneAsk>, arm: std::sync::Arc<TuneArm>, tuners: std::sync::Arc<crate::tuner::Tuners>) -> Self {
        Self { asks, arm, tuners }
    }

    pub fn press(&self) {
        let _ = self.asks.send(TuneAsk::Press);
    }

    pub fn abort(&self) {
        let _ = self.asks.send(TuneAsk::Abort);
    }

    /// Whether Tune still waits for a PTT or the StockCorner's answer, or a StockCorner tunes.
    pub fn busy(&self) -> bool {
        self.arm.waits() || !self.tuners.tuning_slots().is_empty()
    }
}

/// What a press on Tune does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Press {
    /// Tune waits for a PTT.
    Armed,
    /// The tune of today, on A, at once.
    Now,
}

/// What a Yaesu's claim of its transmitter does while Tune waits or holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OnClaim {
    /// Key the radio, as always.
    Key,
    /// Press the StockCorner of B's antenna, and do not key yet.
    PressAndWait,
    /// The StockCorner has not answered yet, or another client's PTT waits for it: do not key.
    Wait,
    /// It answered: key the radio now.
    KeyAnswered,
    /// It did not answer in `HOLD_AT_MOST`: key the radio all the same.
    KeyUnanswered,
    /// Its start is over without an answer (the tuner not ready, no board, no ACK, or busy with
    /// another tune): not keyed, and the press is let go as when its tune is over; it waits for a
    /// fresh press.
    LetGoFailed,
    /// Tune waited, but this radio has no StockCorner on its antenna: key it, the key shows it.
    KeyNoTuner,
}

/// What the SDR's claim does while Tune waits or its tune runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OnSdrClaim {
    /// Claim as always.
    Claim,
    /// Start the tune of today on A, and refuse this PTT.
    TuneAndRefuse,
    /// The tune that this press started runs on: refuse the PTT until it is let go.
    Refuse,
    /// Tune waited, but A's antenna has no StockCorner: claim, the key shows it.
    ClaimNoTuner,
}

/// What a Yaesu's PTT that waits reads of B's StockCorner (`crate::tuner::TunerStatus::seen`):
/// the numbers of the last start it answered and of the last start that is over.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TuneSeen {
    pub acked: u64,
    pub ended: u64,
}

/// What the tick does with a Yaesu set to FM and the tune power for its tune
/// (`crate::yaesu::tune_carrier`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CarrierStep {
    /// Its PTT went while its StockCorner (this slot) still tunes: let that tune go.
    Abort { target: TxTarget, tuner_slot: usize },
    /// Its tune is over and it is not keyed: put it back.
    Restore(TxTarget),
    /// Its tune is over (or failed, or ran past `CARRIER_AT_MOST`) and its PTT still keys it: the
    /// server lets it go, as the radio's own time-out does, and the client is told.
    Release(TxTarget),
}

/// A new PTT while a StockCorner tunes (`TuneArm::tuning_claim`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OnTuning {
    /// No tune, or this press is the one the tune is of: as always.
    Pass,
    /// Refused: it does not transmit until it lets go, also once the tune is over.
    Refuse,
    /// Refused, the first packet of it: say so, and tell the client.
    RefuseFirst,
}

/// What the clients are shown of Tune.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Shown {
    /// Tune waits for a PTT, or for the StockCorner's answer: the key shows it tuning.
    pub waiting: bool,
    /// The last PTT found no StockCorner: the key shows "no tuner".
    pub no_tuner: bool,
    /// The wait for a PTT ran out just now (for its log line).
    pub expired: bool,
    /// A Yaesu's wait for the StockCorner's answer was forgotten just now: its tune is let go.
    pub dropped: Option<TxTarget>,
    /// The last tune that a PTT decided was port B's: the key shows B's tuner.
    pub port_b: bool,
    /// The Yaesu whose PTT decided a tune that is not over: its PTT key shows "Tune".
    pub yaesu_tune: Option<TxTarget>,
}

/// The state of Tune with a Yaesu on B. `busy` is the one thing the transmit path reads when
/// nothing waits: a load, no lock.
#[derive(Default)]
pub struct TuneArm {
    busy: AtomicBool,
    state: std::sync::Mutex<ArmState>,
}

/// A Yaesu's PTT that waits for the StockCorner's answer: whose, since when, for which start.
#[derive(Debug, Clone, Copy)]
struct Held {
    target: TxTarget,
    by: SocketAddr,
    since: Instant,
    /// The number of the start this press sent (`TuneArm::tune_started`).
    start: Option<u64>,
}

/// A Yaesu set for its tune: from its `PressAndWait` until it is put back.
#[derive(Debug, Clone, Copy)]
struct Carrier {
    target: TxTarget,
    since: Instant,
    /// The start it waits for, and on which StockCorner (`TuneArm::tune_started`).
    start: Option<(u64, usize)>,
    keyed_seen: bool,
    /// Since when its wait for the answer is over and it is not keyed.
    unkeyed_since: Option<Instant>,
    abort_sent: bool,
    /// Its tune is over (the last tick's word).
    over: bool,
    /// Its PTT was let go when its tune was over (`CarrierStep::Release`), once.
    release_sent: bool,
}

#[derive(Default)]
struct ArmState {
    /// Until when a press waits, and whose PTT decides: that client's, or anyone's (`None`, a press
    /// on the server's screen or a macro's step).
    armed_until: Option<Instant>,
    armed_by: Option<SocketAddr>,
    held: Option<Held>,
    /// Each SDR press that started a tune, and when its last packet came: one per client.
    sdr_presses: Vec<SdrPress>,
    no_tuner_until: Option<Instant>,
    port_b: bool,
    /// Each Yaesu set for its tune, one per radio.
    carriers: Vec<Carrier>,
    /// How long the last wait for the answer took, for the line that says it keyed.
    last_wait: Duration,
    /// The power a Yaesu tunes with (the server's setting); 0 until the tick set it.
    tune_watts: u8,
    /// A StockCorner tunes, or a start was sent a moment ago (`TuneArm::set_tuning`).
    tuning: bool,
    /// The StockCorners that tune, by slot, as the tick read them: an SDR press's tune of A waits
    /// for the one it went to.
    tuning_slots: crate::tuner::TuningSlots,
    tune_sent_at: Option<Instant>,
    /// Each PTT refused while a StockCorner tuned, of a client on a transmitter, and when its last
    /// packet came: refused until it lets go that transmitter.
    refused: Vec<(SocketAddr, TxTarget, Instant)>,
}

/// An SDR press that started the tune of A: it never transmits, and is held until it lets go.
#[derive(Clone, Copy)]
struct SdrPress {
    by: SocketAddr,
    /// When it started the tune: not over before `TUNE_START_GRACE`, so a tick between the claim
    /// and the start it asks for does not find it over.
    since: Instant,
    last: Instant,
    /// The slot of the StockCorner its start went to: A's when it was claimed, by `tuner_for_a_tune`
    /// (the first while A's position is not known or not an antenna). A turned to another antenna
    /// meanwhile leaves the tune on this one, so this is the one it waits for.
    slot: usize,
    /// Told it is let go once the tune it started was over (`TuneArm::sdr_tunes_over`).
    told: bool,
}

impl ArmState {
    fn busy(&self) -> bool {
        self.waits() || self.tuning || !self.refused.is_empty()
    }

    fn waits(&self) -> bool {
        self.armed_until.is_some() || self.held.is_some() || !self.sdr_presses.is_empty()
    }

    /// Whether a PTT of `by` now decides the port; it takes the wait.
    fn take_wait(&mut self, by: SocketAddr, now: Instant) -> bool {
        let decides = self.armed_until.is_some_and(|until| now < until) && self.armed_by.is_none_or(|a| a == by);
        if decides {
            self.armed_until = None;
        }
        decides
    }
}

impl TuneArm {
    /// Whether anything waits or a StockCorner tunes: false means every PTT goes as always.
    pub fn busy(&self) -> bool {
        self.busy.load(Ordering::Relaxed)
    }

    /// Whether Tune waits for a PTT or the StockCorner's answer, or an SDR press holds a tune (not
    /// the refusals while a StockCorner tunes).
    pub fn waits(&self) -> bool {
        self.busy() && self.with(|s| s.waits())
    }

    /// The tick: the slots of the StockCorners that tune now. Any: a new PTT is refused. An SDR
    /// press's tune of A is over when the one it went to does not (a tune on another, on B or on
    /// the antenna A turned to, does not hold it). A start sent less than `TUNE_START_GRACE` ago
    /// counts as tuning for the first; the press needs no such grace, as its own
    /// (`SdrPress::since`) is the same moment.
    pub fn set_tuning(&self, tuning_slots: crate::tuner::TuningSlots, now: Instant) {
        self.with(|s| {
            let starting = s.tune_sent_at.is_some_and(|at| now.saturating_duration_since(at) < TUNE_START_GRACE);
            s.tuning = !tuning_slots.is_empty() || starting;
            s.tuning_slots = tuning_slots;
            if !starting {
                s.tune_sent_at = None;
            }
        });
    }

    /// A start was sent to a StockCorner: tuning from now on, before the tick reads it.
    pub fn tune_sent(&self, now: Instant) {
        self.with(|s| {
            s.tune_sent_at = Some(now);
            s.tuning = true;
        });
    }

    /// A PTT that asks for a transmitter (a claim) of `addr` on `target` while a StockCorner tunes:
    /// refused, and refused until it lets go that transmitter, also once the tune is over (it was
    /// told it does not transmit). Each transmitter of a client on its own: said once for each.
    /// `own`: this press is the one the tune is of (a Yaesu's that waits for its answer, the SDR's
    /// that started it).
    pub fn tuning_claim(&self, addr: SocketAddr, target: TxTarget, now: Instant, own: bool) -> OnTuning {
        if !self.busy() {
            return OnTuning::Pass;
        }
        self.with(|s| {
            if let Some((_, _, last)) = s.refused.iter_mut().find(|(a, t, _)| *a == addr && *t == target) {
                *last = now;
                return OnTuning::Refuse;
            }
            if s.tuning && !own {
                s.refused.push((addr, target, now));
                return OnTuning::RefuseFirst;
            }
            OnTuning::Pass
        })
    }

    /// A packet without the flag from `addr` on `target`: a press refused there while a StockCorner
    /// tuned is over. Its presses on another transmitter stay refused.
    pub fn tuning_let_go(&self, addr: SocketAddr, target: TxTarget) {
        if !self.busy() {
            return;
        }
        self.with(|s| s.refused.retain(|(a, t, _)| !(*a == addr && *t == target)));
    }

    /// Whether a StockCorner tunes, or a start was just sent: what keys nothing over it asks this
    /// (the CW keying, which has no press a tune can be of).
    pub fn tunes(&self) -> bool {
        self.busy() && self.with(|s| s.tuning)
    }

    /// The tick, after `set_tuning`: each SDR press whose tune of A is over (the StockCorner it went
    /// to done, failed, or never started within `TUNE_START_GRACE`) and not yet told, now told. Its key is let go at the
    /// client; the press stays held, and refused, until its packets say it let go.
    pub fn sdr_tunes_over(&self, now: Instant) -> Vec<SocketAddr> {
        if !self.busy() {
            return Vec::new();
        }
        self.with(|s| {
            let tuning = s.tuning_slots;
            s.sdr_presses.iter_mut().filter(|p| !p.told && !tuning.contains(p.slot) && now.saturating_duration_since(p.since) >= TUNE_START_GRACE).map(|p| {
                p.told = true;
                p.by
            }).collect()
        })
    }

    /// Whether `addr`'s PTT on `target` waits for the StockCorner's answer: the press the tune of B
    /// is of.
    pub fn waits_for_its_tune(&self, target: TxTarget, addr: SocketAddr) -> bool {
        self.busy() && self.with(|s| s.held.is_some_and(|h| h.target == target && h.by == addr))
    }

    fn with<R>(&self, f: impl FnOnce(&mut ArmState) -> R) -> R {
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let r = f(&mut s);
        self.busy.store(s.busy(), Ordering::Relaxed);
        r
    }

    /// A press on Tune, from a client (`by`) or from the server itself (`None`: then anyone's PTT
    /// decides). With a StockCorner on the antenna of a Yaesu on B (`b_tuner`) it waits for that
    /// PTT; otherwise it is the tune of today.
    pub fn press(&self, by: Option<SocketAddr>, now: Instant, b_tuner: bool) -> Press {
        self.with(|s| {
            s.no_tuner_until = None;
            if b_tuner {
                s.armed_until = Some(now + ARMED_FOR);
                s.armed_by = by;
                Press::Armed
            } else {
                s.port_b = false;
                Press::Now
            }
        })
    }

    /// The second press, or an abort: what waits goes. Whether anything waited. An SDR press that
    /// started a tune stays: it does not transmit until it is let go. A Yaesu's PTT that is held
    /// on after this is an ordinary PTT.
    pub fn cancel(&self) -> bool {
        self.with(|s| {
            let was = s.armed_until.is_some() || s.held.is_some();
            (s.armed_until, s.held) = (None, None);
            was
        })
    }

    /// A Yaesu claims its transmitter for `by`. `tuner_here`: it hangs on B and B's antenna has a
    /// StockCorner. `seen`: what that StockCorner says of its starts.
    pub fn radio_claim(&self, target: TxTarget, by: SocketAddr, now: Instant, tuner_here: bool, seen: TuneSeen) -> OnClaim {
        if !self.busy() {
            return OnClaim::Key;
        }
        self.with(|s| {
            if let Some(held) = s.held {
                if held.target != target {
                    return OnClaim::Key;
                }
                if held.by != by {
                    return OnClaim::Wait;
                }
                let key = match held.start {
                    Some(start) if seen.acked >= start => Some(OnClaim::KeyAnswered),
                    Some(start) if seen.ended >= start => Some(OnClaim::LetGoFailed),
                    _ if now.saturating_duration_since(held.since) >= HOLD_AT_MOST => Some(OnClaim::KeyUnanswered),
                    _ => None,
                };
                if let Some(key) = key {
                    s.held = None;
                    s.last_wait = now.saturating_duration_since(held.since);
                    if key == OnClaim::LetGoFailed {
                        s.refused.push((by, target, now));
                    }
                    return key;
                }
                return OnClaim::Wait;
            }
            if s.take_wait(by, now) {
                if tuner_here {
                    s.held = Some(Held { target, by, since: now, start: None });
                    s.port_b = true;
                    s.carriers.retain(|c| c.target != target);
                    s.carriers.push(Carrier { target, since: now, start: None, keyed_seen: false, unkeyed_since: None, abort_sent: false, over: false, release_sent: false });
                    return OnClaim::PressAndWait;
                }
                s.no_tuner_until = Some(now + NO_TUNER_SHOWN_FOR);
                return OnClaim::KeyNoTuner;
            }
            OnClaim::Key
        })
    }

    /// The number of the start that `PressAndWait` sent for `target`, on the StockCorner of
    /// `tuner_slot`: its PTT waits for that one, and it is put back after that one.
    pub fn tune_started(&self, target: TxTarget, start: u64, tuner_slot: usize) {
        self.with(|s| {
            if let Some(held) = s.held.as_mut().filter(|h| h.target == target) {
                held.start = Some(start);
            }
            if let Some(c) = s.carriers.iter_mut().find(|c| c.target == target) {
                c.start = Some((start, tuner_slot));
            }
        });
    }

    /// The power a Yaesu tunes with, from the server's setting (the tick).
    pub fn set_tune_watts(&self, watts: u8) {
        self.with(|s| s.tune_watts = watts);
    }

    /// That power; the default until the tick set it.
    pub fn tune_watts(&self) -> u8 {
        match self.with(|s| s.tune_watts) {
            0 => crate::yaesu::tune_carrier::DEFAULT_TUNE_WATTS,
            w => w,
        }
    }

    /// How long the last wait for the StockCorner's answer took, up to the key.
    pub fn last_wait(&self) -> Duration {
        self.with(|s| s.last_wait)
    }

    /// The tick, for each Yaesu set for its tune: let its StockCorner go when its PTT went while it
    /// tunes, and put it back once its tune is over and it is not keyed (`keyed`: this server keys
    /// it; `seen`: a StockCorner's word on its starts, by slot). One condition for every way it
    /// ends: a let-go, an abort, a wait no packet came for, a refused claim, the link gone.
    pub fn carrier_steps(&self, now: Instant, keyed: impl Fn(TxTarget) -> bool, seen: impl Fn(usize) -> TuneSeen) -> Vec<CarrierStep> {
        self.with(|s| {
            let held = s.held.map(|h| h.target);
            let mut steps = Vec::new();
            s.carriers.retain_mut(|c| {
                let over = c.start.is_none_or(|(start, slot)| seen(slot).ended >= start);
                c.over = over;
                if held == Some(c.target) {
                    return true;
                }
                let too_long = now.saturating_duration_since(c.since) >= CARRIER_AT_MOST;
                if keyed(c.target) {
                    c.keyed_seen = true;
                    c.unkeyed_since = None;
                    // Its tune is over, or failed, and its PTT keys it still: let it go, once.
                    if (over || too_long) && !c.release_sent {
                        c.release_sent = true;
                        steps.push(CarrierStep::Release(c.target));
                    }
                    return true;
                }
                if too_long {
                    steps.push(CarrierStep::Restore(c.target));
                    return false;
                }
                let unkeyed_since = *c.unkeyed_since.get_or_insert(now);
                if over && (c.keyed_seen || now.saturating_duration_since(unkeyed_since) >= CARRIER_GAP) {
                    steps.push(CarrierStep::Restore(c.target));
                    return false;
                }
                if let (false, true, Some((_, tuner_slot))) = (over, c.keyed_seen, c.start) {
                    if !c.abort_sent {
                        c.abort_sent = true;
                        steps.push(CarrierStep::Abort { target: c.target, tuner_slot });
                    }
                }
                true
            });
            steps
        })
    }

    /// A Yaesu's packet without the flag from `by`: its wait for the StockCorner's answer ends
    /// unkeyed. Another client's packet ends nothing. Whether a wait ended (its StockCorner is
    /// then let go).
    pub fn radio_let_go(&self, target: TxTarget, by: SocketAddr) -> bool {
        if !self.busy() {
            return false;
        }
        self.with(|s| {
            if s.held.is_some_and(|h| h.target == target && h.by == by) {
                s.held = None;
                true
            } else {
                false
            }
        })
    }

    /// The SDR's claim, from `addr`. `a_tuner_slot`: the slot of the StockCorner its start goes to, by
    /// `tuner_for_a_tune` (A's antenna's, the first while A's position is not known or not an antenna);
    /// `None` when there is none.
    pub fn sdr_claim(&self, addr: SocketAddr, now: Instant, a_tuner_slot: Option<usize>) -> OnSdrClaim {
        if !self.busy() {
            return OnSdrClaim::Claim;
        }
        self.with(|s| {
            if let Some(p) = s.sdr_presses.iter_mut().find(|p| p.by == addr) {
                p.last = now;
                return OnSdrClaim::Refuse;
            }
            if s.take_wait(addr, now) {
                if let Some(slot) = a_tuner_slot {
                    s.sdr_presses.push(SdrPress { by: addr, since: now, last: now, slot, told: false });
                    s.port_b = false;
                    return OnSdrClaim::TuneAndRefuse;
                }
                s.no_tuner_until = Some(now + NO_TUNER_SHOWN_FOR);
                return OnSdrClaim::ClaimNoTuner;
            }
            OnSdrClaim::Claim
        })
    }

    /// Whether the arm holds a press of `addr` on the SDR (one that started the tune of A).
    pub fn sdr_press_held(&self, addr: SocketAddr) -> bool {
        self.with(|s| s.sdr_presses.iter().any(|p| p.by == addr))
    }

    /// The SDR's packet without the flag from `addr`: its press that started a tune is over.
    pub fn sdr_let_go(&self, addr: SocketAddr) {
        if !self.busy() {
            return;
        }
        self.with(|s| s.sdr_presses.retain(|p| p.by != addr));
    }

    /// What the key shows now; a wait that ran out goes here.
    pub fn shown(&self, now: Instant) -> Shown {
        self.with(|s| {
            let expired = s.armed_until.is_some_and(|until| now >= until);
            if expired {
                s.armed_until = None;
            }
            let dropped = s.held.filter(|h| now.saturating_duration_since(h.since) >= HELD_FORGOTTEN_AFTER).map(|h| h.target);
            if dropped.is_some() {
                s.held = None;
            }
            s.sdr_presses.retain(|p| now.saturating_duration_since(p.last) < HELD_FORGOTTEN_AFTER);
            s.refused.retain(|(_, _, last)| now.saturating_duration_since(*last) < HELD_FORGOTTEN_AFTER);
            if s.no_tuner_until.is_some_and(|until| now >= until) {
                s.no_tuner_until = None;
            }
            Shown {
                waiting: s.armed_until.is_some() || s.held.is_some(),
                no_tuner: s.no_tuner_until.is_some(),
                expired,
                dropped,
                port_b: s.port_b,
                yaesu_tune: s.held.map(|h| h.target).or_else(|| s.carriers.iter().find(|c| !c.over).map(|c| c.target)),
            }
        })
    }

    /// A Yaesu waits for the StockCorner's answer: it counts as on the air for port B.
    pub fn holds(&self, target: TxTarget) -> bool {
        self.busy() && self.with(|s| s.held.is_some_and(|h| h.target == target))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slots(s: &[usize]) -> crate::tuner::TuningSlots {
        s.iter().copied().collect()
    }

    fn addr(n: u16) -> SocketAddr {
        SocketAddr::from(([127, 0, 0, 1], n))
    }

    #[test]
    fn the_setting_names_a_slot_or_rx2() {
        assert_eq!([b_radio_from_config("0"), b_radio_from_config("1"), b_radio_from_config(" 2 "), b_radio_from_config("3"), b_radio_from_config("")], [0, 1, 2, 0, 0]);
        assert_eq!([yaesu_slot_on_b(0), yaesu_slot_on_b(1), yaesu_slot_on_b(2)], [None, Some(0), Some(1)]);
        assert_eq!([target_of_slot(0), target_of_slot(1)], [TxTarget::Yaesu1, TxTarget::Yaesu2]);
    }

    /// A Yaesu on B is refused on a receive-only antenna, and only that Yaesu, only on B, only
    /// when the position is known.
    #[test]
    fn a_yaesu_on_b_is_refused_on_a_receive_only_antenna() {
        let mut rx_only = [false; 6];
        rx_only[2] = true;
        for b_radio in 0..=2u8 {
            for slot in 0..2 {
                for switch_b in 0..=7u8 {
                    let want = b_radio == slot as u8 + 1 && switch_b == 3;
                    assert_eq!(yaesu_on_rx_only(b_radio, slot, switch_b, &rx_only), want, "B {b_radio}, slot {slot}, at {switch_b}");
                }
            }
        }
        assert!(!yaesu_on_rx_only(1, 0, 3, &[false; 6]), "no antenna marked");
    }

    const NOTHING: TuneSeen = TuneSeen { acked: 0, ended: 0 };

    fn me(n: u16) -> Option<SocketAddr> {
        Some(addr(n))
    }

    /// The StockCorner answered start `n`.
    fn acked(n: u64) -> TuneSeen {
        TuneSeen { acked: n, ended: n.saturating_sub(1) }
    }

    /// Without a StockCorner on B's antenna a press is today's tune; with one it waits, and the
    /// next PTT of the Yaesu on B presses it and keys once it answered that start. Twice.
    #[test]
    fn a_press_waits_for_the_ptt_that_decides() {
        let arm = TuneArm::default();
        let t0 = Instant::now();
        assert_eq!(arm.press(me(1), t0, false), Press::Now);
        assert!(!arm.busy(), "today's tune: nothing waits");
        for pass in 0..2u64 {
            let t = t0 + Duration::from_secs(30 * pass);
            let start = pass + 1;
            assert_eq!(arm.press(me(1), t, true), Press::Armed, "pass {pass}");
            assert!(arm.busy() && arm.shown(t).waiting, "pass {pass}: it waits");
            assert_eq!(arm.radio_claim(TxTarget::Yaesu2, addr(1), t + Duration::from_secs(1), true, NOTHING), OnClaim::PressAndWait, "pass {pass}");
            arm.tune_started(TxTarget::Yaesu2, start, 0);
            assert!(arm.holds(TxTarget::Yaesu2) && !arm.holds(TxTarget::Yaesu1), "pass {pass}: on the air for B");
            assert_eq!(arm.radio_claim(TxTarget::Yaesu1, addr(1), t + Duration::from_millis(1100), false, NOTHING), OnClaim::Key, "pass {pass}: another radio is not held");
            assert_eq!(arm.radio_claim(TxTarget::Yaesu2, addr(1), t + Duration::from_millis(1100), true, acked(start - 1)), OnClaim::Wait, "pass {pass}: an older start's answer is not this one's");
            assert_eq!(arm.radio_claim(TxTarget::Yaesu2, addr(1), t + Duration::from_millis(1200), true, acked(start)), OnClaim::KeyAnswered, "pass {pass}: answered");
            assert!(!arm.busy(), "pass {pass}: nothing waits any more");
            assert_eq!(arm.radio_claim(TxTarget::Yaesu2, addr(1), t + Duration::from_millis(1300), true, acked(start)), OnClaim::Key, "pass {pass}: the next PTT as always");
        }
    }

    /// Only the PTT of the client that pressed decides: another's goes as always, and the wait
    /// stays for the one that pressed. A press of the server's own (no client) lets anyone's PTT
    /// decide. Twice.
    #[test]
    fn only_the_client_that_pressed_decides() {
        let arm = TuneArm::default();
        let t = Instant::now();
        for pass in 0..2 {
            arm.press(me(1), t, true);
            assert_eq!(arm.radio_claim(TxTarget::Yaesu1, addr(2), t, true, NOTHING), OnClaim::Key, "pass {pass}: another client's");
            assert_eq!(arm.sdr_claim(addr(2), t, Some(0)), OnSdrClaim::Claim, "pass {pass}: another client's SDR");
            assert!(arm.shown(t).waiting, "pass {pass}: still waiting");
            assert_eq!(arm.radio_claim(TxTarget::Yaesu1, addr(1), t, true, NOTHING), OnClaim::PressAndWait, "pass {pass}");
            arm.tune_started(TxTarget::Yaesu1, 1, 0);
            assert_eq!(arm.radio_claim(TxTarget::Yaesu1, addr(1), t, true, acked(1)), OnClaim::KeyAnswered, "pass {pass}");
            arm.press(None, t, true);
            assert_eq!(arm.radio_claim(TxTarget::Yaesu1, addr(2), t, true, NOTHING), OnClaim::PressAndWait, "pass {pass}: the server's press, any client");
            arm.cancel();
            arm.press(None, t, true);
            assert_eq!(arm.sdr_claim(addr(3), t, Some(0)), OnSdrClaim::TuneAndRefuse, "pass {pass}: and the SDR of any client");
            arm.sdr_let_go(addr(3));
            assert!(!arm.busy(), "pass {pass}");
        }
    }

    /// No answer in `HOLD_AT_MOST`: the radio is keyed all the same. A start that is over without
    /// an answer keys it at once. A let-go before ends the wait unkeyed, and the next PTT is an
    /// ordinary one.
    #[test]
    fn a_wait_for_the_answer_ends() {
        let arm = TuneArm::default();
        let t = Instant::now();
        arm.press(me(1), t, true);
        assert_eq!(arm.radio_claim(TxTarget::Yaesu1, addr(1), t, true, NOTHING), OnClaim::PressAndWait);
        arm.tune_started(TxTarget::Yaesu1, 1, 0);
        assert_eq!(arm.radio_claim(TxTarget::Yaesu1, addr(1), t + HOLD_AT_MOST - Duration::from_millis(1), true, NOTHING), OnClaim::Wait);
        assert_eq!(arm.radio_claim(TxTarget::Yaesu1, addr(1), t + HOLD_AT_MOST, true, NOTHING), OnClaim::KeyUnanswered);
        arm.press(me(1), t, true);
        assert_eq!(arm.radio_claim(TxTarget::Yaesu1, addr(1), t, true, NOTHING), OnClaim::PressAndWait);
        arm.tune_started(TxTarget::Yaesu1, 2, 0);
        assert_eq!(arm.radio_claim(TxTarget::Yaesu1, addr(1), t, true, TuneSeen { acked: 0, ended: 1 }), OnClaim::Wait, "an older start is over");
        assert_eq!(arm.radio_claim(TxTarget::Yaesu1, addr(1), t, true, TuneSeen { acked: 0, ended: 2 }), OnClaim::LetGoFailed, "this one is over unanswered");
        // Not keyed, and its next packets are refused until it lets go.
        assert_eq!(arm.tuning_claim(addr(1), TxTarget::Yaesu1, t, false), OnTuning::Refuse, "its next packet");
        arm.tuning_let_go(addr(1), TxTarget::Yaesu1);
        arm.press(me(1), t, true);
        assert_eq!(arm.radio_claim(TxTarget::Yaesu1, addr(1), t, true, NOTHING), OnClaim::PressAndWait);
        assert!(!arm.radio_let_go(TxTarget::Yaesu2, addr(1)), "another radio's let-go");
        assert!(arm.radio_let_go(TxTarget::Yaesu1, addr(1)), "its let-go ends the wait");
        assert!(!arm.busy());
        assert_eq!(arm.radio_claim(TxTarget::Yaesu1, addr(1), t + Duration::from_millis(100), true, NOTHING), OnClaim::Key, "a new press, as always");
    }

    /// The wait for the answer is longer than the answer was measured to take (0.40 to 0.45 s,
    /// ADC steps of 100 ms on top), and ends before a wait no packet came for is forgotten.
    #[test]
    fn the_wait_for_the_answer_fits_the_measured_answer() {
        assert!(HOLD_AT_MOST >= Duration::from_secs(1), "{HOLD_AT_MOST:?}");
        assert!(HOLD_AT_MOST < HELD_FORGOTTEN_AFTER, "{HOLD_AT_MOST:?}");
    }

    /// A PTT that finds no StockCorner keys as always and shows it; a wait runs out after
    /// `ARMED_FOR`, once; a second press cancels.
    #[test]
    fn a_wait_finds_no_tuner_runs_out_or_is_cancelled() {
        let arm = TuneArm::default();
        let t = Instant::now();
        arm.press(me(1), t, true);
        assert_eq!(arm.radio_claim(TxTarget::Yaesu1, addr(1), t, false, NOTHING), OnClaim::KeyNoTuner);
        assert_eq!(arm.shown(t + Duration::from_secs(1)), Shown { no_tuner: true, ..Shown::default() });
        assert_eq!(arm.shown(t + NO_TUNER_SHOWN_FOR), Shown::default(), "shown for a while");
        arm.press(me(1), t, true);
        assert!(!arm.shown(t + ARMED_FOR - Duration::from_millis(1)).expired);
        assert_eq!(arm.shown(t + ARMED_FOR), Shown { expired: true, ..Shown::default() });
        assert_eq!(arm.shown(t + ARMED_FOR), Shown::default(), "it ran out once");
        assert_eq!(arm.radio_claim(TxTarget::Yaesu1, addr(1), t + ARMED_FOR, true, NOTHING), OnClaim::Key, "a PTT after it, as always");
        arm.press(me(1), t, true);
        assert!(arm.cancel(), "the second press");
        assert!(!arm.cancel() && !arm.busy());
        assert_eq!(arm.radio_claim(TxTarget::Yaesu1, addr(1), t, true, NOTHING), OnClaim::Key);
    }

    /// The SDR's PTT while Tune waits: with a StockCorner on A it starts today's tune and is
    /// refused until that press is let go; without one it transmits and the key shows it. Twice.
    #[test]
    fn the_sdr_s_ptt_while_tune_waits() {
        let arm = TuneArm::default();
        let t = Instant::now();
        for pass in 0..2 {
            arm.press(me(1), t, true);
            assert_eq!(arm.sdr_claim(addr(1), t, Some(0)), OnSdrClaim::TuneAndRefuse, "pass {pass}");
            assert_eq!(arm.sdr_claim(addr(1), t, Some(0)), OnSdrClaim::Refuse, "pass {pass}: held on, refused");
            assert_eq!(arm.sdr_claim(addr(2), t, Some(0)), OnSdrClaim::Claim, "pass {pass}: another client as always");
            arm.sdr_let_go(addr(2));
            assert_eq!(arm.sdr_claim(addr(1), t, Some(0)), OnSdrClaim::Refuse, "pass {pass}: another's let-go is not this one's");
            arm.sdr_let_go(addr(1));
            assert!(!arm.busy(), "pass {pass}");
            assert_eq!(arm.sdr_claim(addr(1), t, Some(0)), OnSdrClaim::Claim, "pass {pass}: the next press as always");
        }
        arm.press(me(1), t, true);
        assert_eq!(arm.sdr_claim(addr(1), t, None), OnSdrClaim::ClaimNoTuner);
        assert!(arm.shown(t).no_tuner);
    }

    /// Where the network loop asks the arm, each once: both transmit paths ask it only while
    /// something waits and before their claim, the press and the abort, the tick that shows it.
    /// The radio's path asks it only for a claim the radio itself would allow.
    #[test]
    fn the_network_asks_the_arm_where_the_ptt_is_decided() {
        let src = include_str!("network.rs");
        let code = sdr_remote_core::source_text::production_code(src);
        let count = |pat: &str| code.matches(pat).count();
        let count_at = |pat: &str| code.find(pat).unwrap_or_else(|| panic!("{pat}"));
        for (pat, n) in [
            ("if self.tune_arm.busy() && self.tune_arm_holds_", 2),
            ("self.tune_arm.radio_claim(target, addr, Instant::now(), tuner.is_some(), seen)", 1),
            ("let seen = tuner.as_ref().map(|t| t.status().seen()).unwrap_or_default();", 1),
            ("self.tune_arm.tune_started(target, t.start_own_carrier(), t.slot_index());", 1),
            ("self.tune_arm.radio_let_go(target, addr)", 1),
            ("self.tune_arm.sdr_claim(addr, Instant::now(), a_tuner.as_ref().map(|t| t.slot_index()))", 1),
            ("self.tune_arm.sdr_let_go(addr);", 1),
            ("crate::amplitec_b::TuneAsk::Press if self.tune_arm.cancel() => {", 1),
            ("crate::amplitec_b::TuneAsk::Press => match self.tune_arm.press(by, Instant::now(), self.b_tuner().is_some()) {", 1),
            // One Tune key for the three callers: a client's press and abort, and the server's
            // screen and macros through `TuneKey`.
            ("CMD_TUNE_START => self.tune_key(Some(addr), crate::amplitec_b::TuneAsk::Press),", 1),
            ("CMD_TUNE_ABORT => self.tune_key(Some(addr), crate::amplitec_b::TuneAsk::Abort),", 1),
            ("Some(ask) = tune_asks.recv() => {\n                    self.tune_key(None, ask);", 1),
            ("self.tune_key(", 3),
            ("let tune_shown = tune_arm.shown(std::time::Instant::now());", 1),
            ("start_own_carrier()", 1),
            ("TunerCmd::StartTuneOwnCarrier", 0),
            (".tune_arm.", 23), // every use: the nine above, the tune power, the time to key, the abort's cancel, the clone for the tick, the SDR's held press, the refusal while a StockCorner tunes (three starts said, two let-gos, its claim, the Yaesu's own press, the SDR's), and the CW gate's
            // B's StockCorner is let go on each of its three ends: a let-go before the answer,
            // a wait no packet came for (the link went), and a press again or an abort.
            ("if let Some(t) = self.b_tuner_for(target) {\n                    t.send_command(crate::tuner::TunerCmd::AbortTune);", 1),
            ("if let Some(t) = b_tuner.as_ref() {\n                                    t.send_command(crate::tuner::TunerCmd::AbortTune);", 1),
            ("if let Some(b) = self.b_tuner() {\n                    b.send_command(crate::tuner::TunerCmd::AbortTune);", 1),
            ("for t in a.into_iter().chain(self.b_tuner()).chain(tuning) {\n                    if !to_abort.iter().any(|x| Arc::ptr_eq(x, &t)) {", 1),
            // The tick sets each Yaesu's refusal on B's receive-only antenna, and the Amplitec's B.
            ("for (slot, radio) in [&_yaesu, &_yaesu2].into_iter().enumerate() {", 1),
            ("let rx_only = crate::amplitec_b::yaesu_on_rx_only(b_radio, slot, switch_b, &live_config.amplitec_tx_blocked);", 1),
            ("st.on_rx_only_antenna = rx_only;", 1),
            ("amp.air().set_b_radio(b_radio);", 1),
            // Every start of a Yaesu's transmission asks its one refusal: the voice PTT's claim,
            // the ATU of each slot, the CW admission; and the arm's own look before the claim, which
            // asks it in `the_radio_keeps_the_arm_off` with what the radio says it transmits.
            ("tx_start_refusal()", 4),
            ("crate::amplitec_b::the_radio_keeps_the_arm_off(", 1),
        ] {
            assert_eq!(count(pat), n, "{pat}");
        }
        let radio = &code[code.find("        macro_rules! radio_audio {").unwrap()..];
        let ask = radio.find("if self.tune_arm.busy() && self.tune_arm_holds_radio_packet(").unwrap();
        assert!(ask < radio.find("let claimed = intake_gate!(").unwrap(), "the radio's: before its claim");
        let thetis = code.find("if intake_gate!(target, addr, audio_pkt.sequence, arrival, \"Thetis\", None) {").unwrap();
        let sdr = code[..thetis].rfind("if self.tune_arm.busy() && self.tune_arm_holds_sdr_packet(").unwrap();
        assert!(thetis - sdr < 300, "the SDR's: just before its claim");
        // The radio's: only for a claim the radio itself would allow.
        let holds = &code[code.find("    fn tune_arm_holds_radio_packet(").unwrap()..code.find("    fn tune_arm_holds_sdr_packet(").unwrap()];
        assert!(holds.contains("        if !crate::amplitec_b::the_arm_may_answer(arrival) || crate::amplitec_b::the_radio_keeps_the_arm_off(&radio.status_arc().lock().unwrap()) {\n            return false;"));
        // And the SDR's through the same rule: a second client's PTT answers nothing.
        let sdr_holds = &code[code.find("    fn tune_arm_holds_sdr_packet(").unwrap()..code.find("    fn key_radio(").unwrap()];
        assert!(sdr_holds.contains("        if !crate::amplitec_b::the_sdr_arm_may_answer(arrival, self.tune_arm.sdr_press_held(addr)) {\n            return false;"));
        assert_eq!(count("crate::amplitec_b::the_arm_may_answer(arrival)"), 1);
        // A press with no wait starts the tune of A at once (the Tune of the clients, the server's
        // screen and the macros).
        assert_eq!(count("crate::amplitec_b::Press::Now => match a.as_ref() {\n                    Some(a) => {\n                        info!(\"Tuner: tune requested by {} ({})\", who, a.label());\n                        self.tune_arm.tune_sent(Instant::now());\n                        a.send_command(crate::tuner::TunerCmd::StartTune);"), 1);
        // Every start a PTT may not key over is said to the arm before it goes: the key's, the SDR
        // press's, and the Yaesu's own carrier.
        assert_eq!(count("self.tune_arm.tune_sent(Instant::now());\n"), 3);
        assert_eq!(count("self.tune_arm.tune_sent(Instant::now());\n                    t.send_command(crate::tuner::TunerCmd::StartTune);"), 1);
        assert_eq!(count("self.tune_arm.tune_sent(Instant::now());\n                    self.tune_arm.tune_started(target, t.start_own_carrier(), t.slot_index());"), 1);
        // And no StartTune without its `tune_sent` just above (the two pinned here).
        assert_eq!(count("TunerCmd::StartTune)"), 2);
        // And the tick says whether one tunes, before it reads what the key shows.
        let set = count_at("tune_arm.set_tuning(tuners.tuning_slots(), std::time::Instant::now());");
        assert!(set < count_at("let tune_shown = tune_arm.shown(std::time::Instant::now());"));
        // A's antenna without a StockCorner: nothing tuned, and the key keeps waiting and aborting.
        assert_eq!(count("None => info!(\"Tuner: tune requested by {}: no StockCorner on port A's antenna, nothing tuned\", who),"), 1);
        // A new PTT while a StockCorner tunes: each gate asks the refusal right after its let-go, the
        // press its tune is of passing, and the client is told as when the server lets go.
        let radio_gate = &code[code.find("    fn tune_arm_holds_radio_packet(").unwrap()..code.find("    fn tune_arm_holds_sdr_packet(").unwrap()];
        assert!(radio_gate.contains("            self.tune_arm.tuning_let_go(addr, target);\n            return false;\n        }\n        if self.refused_while_tuning(target, addr, arrival, self.tune_arm.waits_for_its_tune(target, addr)) {\n            return true;\n        }\n        if !crate::amplitec_b::the_arm_may_answer("));
        let sdr_gate = &code[code.find("    fn tune_arm_holds_sdr_packet(").unwrap()..code.find("    fn key_radio(").unwrap()];
        assert!(sdr_gate.contains("            self.tune_arm.tuning_let_go(addr, crate::session::TxTarget::Thetis);\n            return false;\n        }\n        if self.refused_while_tuning(crate::session::TxTarget::Thetis, addr, arrival, self.tune_arm.sdr_press_held(addr)) {\n            return true;\n        }\n        if !crate::amplitec_b::the_sdr_arm_may_answer("));
        let refusal = &code[code.find("    fn refused_while_tuning(").unwrap()..code.find("    fn tell_let_go(").unwrap()];
        assert!(refusal.contains("if crate::tx_intake::intake(arrival) != crate::tx_intake::Intake::Claim {\n            return false;"), "a claim only");
        assert!(refusal.contains("crate::amplitec_b::OnTuning::Refuse => true,"));
        assert!(refusal.contains("match self.tune_arm.tuning_claim(addr, target, Instant::now(), own) {"), "asked for its own transmitter");
        assert_eq!(count("tuning_claim("), 1);
        assert!(refusal.contains("self.tell_let_go(target, addr);\n                true"));
        assert_eq!(count("PttDeniedPacket::serialize(&mut buf, denied_target_of(target), Denial::ServerReleased);\n    match socket.try_send_to(&buf, addr) {"), 1);
        assert_eq!(count("tell_let_go_by(&self.socket, target, addr);"), 1, "the gates' tell is the tick's");
        // The SDR press that started the tune of A: let go at the client once that tune is over, in
        // the tick right after it says whether one tunes, through the same tell.
        let over = count_at("for by in tune_arm.sdr_tunes_over(std::time::Instant::now()) {\n                                info!(\"Tuner: the tune of port A is over: the SDR PTT of {} let go, telling the client\", by);\n                                tell_let_go_by(&socket, crate::session::TxTarget::Thetis, by);\n                            }");
        assert!(set < over && over < count_at("let tune_shown = tune_arm.shown(std::time::Instant::now());"), "after set_tuning, before the key is read");
        assert_eq!(count("sdr_tunes_over("), 1);
        // CW: refused while a StockCorner tunes, first among the gates that key (before the Yaesu's
        // admission and Thetis's MOX), through the one exit that discards its edges.
        let cw = &code[code.find("                        Packet::CwEdges(pkt) => {").unwrap()..];
        let cw_gate = cw.find("if self.tune_arm.tunes() {\n                                    if self.cw_denied.should_send(addr, now_ms) {\n                                        warn!(\"Client {} keys CW while a StockCorner tunes: refused\", addr);").unwrap();
        assert!(cw_gate < cw.find("if pkt.target != 0 {\n                                    // A Yaesu: keyed through PC KEYING").unwrap());
        assert!(cw_gate > cw.find("let admitted: Option<bool> = 'gate: {").unwrap());
        assert!(cw[cw_gate..].find("break 'gate None;").unwrap() < 700);
        assert_eq!(count("self.tune_arm.tunes()"), 1);
        // Whose PTT tunes: A's StockCorner tuning, read once a tick (`a_tunes_now`), for the tuner
        // packet; the arm gets the slots of all that tune.
        assert_eq!(count("a_tuner.as_ref().is_some_and(|t| t.status().state == crate::tuner::TUNER_TUNING)"), 1);
        // A tune over without an answer keys nothing: told, and the packet held.
        assert_eq!(count("not keyed, its PTT let go\", target);\n                self.tell_let_go(target, addr);\n                true"), 1);
        // The tune of a Yaesu over while its PTT keys it: let go through the radio's own release.
        assert_eq!(count("Some(crate::amplitec_b::CarrierOrder::LetGo { yaesu_slot }) => {"), 1);
        assert_eq!(count("y.send_command(crate::yaesu::YaesuCmd::TuneOverRelease);"), 1);
        // To the radio of its slot, as the put back below it.
        assert_eq!(count("let-go asked\", step);\n                                        if let Some(y) = [&_yaesu, &_yaesu2][yaesu_slot].as_ref() {\n                                            y.send_command(crate::yaesu::YaesuCmd::TuneOverRelease);\n                                        }\n                                    }"), 1);
        assert_eq!(count("[&_yaesu, &_yaesu2][yaesu_slot]"), 2, "the let-go and the put back, each to its own");
        // The tuner packet: grey and idle when A has none, and whose PTT tunes.
        assert_eq!(count("let tuner_shows = crate::amplitec_b::tuner_shows(a_tuner.is_some(), shows_b, tune_shown.yaesu_tune, a_tunes_now, b_tuner.as_ref().and(b_slot));"), 1);
        // B's slot is the one `b_yaesu` and `b_tuner` were looked up by.
        assert_eq!(count("let b_slot = amplitec.as_ref().and_then(|a| crate::amplitec_b::yaesu_slot_on_b(a.air().b_radio()));\n                            let b_yaesu = b_slot.and_then(|slot| [&_yaesu, &_yaesu2][slot].clone());"), 1);
        // Idle when A has none, but not while a PTT is waited for: that shows as tuning.
        assert_eq!(count("switch_a: if tuner_shows.a_no_tuner && !tune_shown.waiting { crate::tuner::TUNER_IDLE } else { ts_for_broadcast.state },"), 1);
        assert_eq!(count("let broadcast_state = if tune_shown.waiting {\n                                    // Waiting for a PTT, or for the StockCorner's answer: as tuning.\n                                    crate::tuner::TUNER_TUNING"), 1);
        assert_eq!(count("                                    tuner_shows,\n"), 1);
        // The Amplitec's A position read through the one range check.
        assert_eq!(count(".map(|a| a.status().switch_a)\n                                .and_then(crate::amplitec_b::antenna);"), 1);
        assert_eq!(count("(1..=6).contains("), 0, "no second spelling of the range");
        // No return after it: without A's StockCorner the key still waits for B and aborts.
        assert_eq!(count("        let a = self.a_tuner();\n        let who = "), 1);
        // The SDR's PTT asks the same choice, with nothing beside it.
        assert_eq!(count("        let a_tuner = self.a_tuner();\n        match self.tune_arm.sdr_claim("), 1);
        assert_eq!(count("tuners.primary()"), 1, "only the packet's state when A has none");
        // One choice of A's StockCorner for the key and for the tuner packet, each from A's position.
        assert_eq!(count("crate::amplitec_b::tuner_for_a_tune("), 2);
        assert_eq!(count("        crate::amplitec_b::tuner_for_a_tune(self.amplitec.as_ref().map(|a| a.status().switch_a), &self.tuners)\n    }"), 1);
        assert_eq!(count("let can_tune = !tune_shown.no_tuner && (b_tuner.is_some() || a_tuner.is_some());"), 1, "can_tune by the same choice");
        // Without one on A's antenna the packet still goes, with the first one's state: else a client
        // keeps an older packet that said it could tune.
        assert_eq!(count("let active_tuner = if shows_b { b_tuner.clone() } else { a_tuner.clone().or_else(|| tuners.primary()) };"), 1);
        assert_eq!(count("let a_tuner = crate::amplitec_b::tuner_for_a_tune(active_amplitec_pos, &tuners);"), 1);
        // The SDR press's tune of A waits for the StockCorner its start went to: the claim takes the
        // slot of the same lookup as the start (pinned above). One call gives the arm the tuning
        // slots; which ones is pinned further up (`tune_arm.set_tuning(tuners.tuning_slots(), ...)`).
        assert_eq!(count("tune_arm.set_tuning("), 1);
        assert_eq!(count("let a_tunes_now = a_tuner.as_ref().is_some_and(|t| t.status().state == crate::tuner::TUNER_TUNING);"), 1);
        // A's antenna first, the first StockCorner only after it.
        let here = sdr_remote_core::source_text::production_code(include_str!("amplitec_b.rs"));
        assert_eq!(here.matches("    match switch_a.and_then(antenna) {\n        Some(p) => tuners.for_amplitec_pos(p),\n        None => tuners.primary(),\n    }").count(), 1);
        // The tick forgets an old wait before it asks for the carrier steps: a radio that still
        // waits is not put back, so a wait that stayed would keep it in FM.
        let shown = code.find("let tune_shown = tune_arm.shown(std::time::Instant::now());").unwrap();
        assert!(shown < code.find("let carrier_steps = tune_arm.carrier_steps(").unwrap());
        // A wait keys nothing by itself: the only key after it is the claim of a packet with the flag.
        assert_eq!(count("crate::amplitec_b::OnClaim::Wait => true,"), 1);
        assert_eq!(count("crate::amplitec_b::OnSdrClaim::Refuse => true,"), 1);
        // A packet held while the tune is set up is not claimed either.
        for held in [
            "self.tune_arm.tune_started(target, t.start_own_carrier(), t.slot_index());\n                }\n                true\n",
            "t.send_command(crate::tuner::TunerCmd::StartTune);\n                }\n                true\n",
        ] {
            assert_eq!(count(held), 1, "a packet held while the tune is set up: {held}");
        }
        // The own-carrier tune is started by the radio's arm, not the SDR's.
        let own = code.find("t.start_own_carrier()").unwrap();
        let sdr_fn = code.find("    fn tune_arm_holds_sdr_packet(").unwrap();
        assert!(code.find("    fn tune_arm_holds_radio_packet(").unwrap() < own && own < sdr_fn, "the own-carrier tune is started by the radio's arm");
        // The server's screen and its macros start no tune of their own: they press the key.
        for (name, other) in [("macros.rs", include_str!("macros.rs")), ("ui/tuner.rs", include_str!("ui/tuner.rs"))] {
            let other = sdr_remote_core::source_text::production_code(other);
            assert_eq!(other.matches("TunerCmd::").count(), 0, "{name}");
            assert_eq!(other.matches("key.press();").count(), 1, "{name}");
            assert_eq!(other.matches("key.abort();").count(), if name == "macros.rs" { 2 } else { 1 }, "{name}");
        }
        // FM and the tune power go to the radio before its StockCorner is pressed, and so before
        // its key, in the radio's one queue; the tick puts it back by one condition.
        let press = &code[code.find("crate::amplitec_b::OnClaim::PressAndWait => {").unwrap()..code.find("crate::amplitec_b::OnClaim::Wait => true,").unwrap()];
        let set = press.find("radio.send_command(crate::yaesu::YaesuCmd::TuneCarrierSet(self.tune_arm.tune_watts()));").unwrap();
        assert!(set < press.find("t.start_own_carrier()").unwrap());
        for (pat, n) in [
            ("YaesuCmd::TuneCarrierSet(", 1),
            ("YaesuCmd::TuneCarrierRestore", 1),
            ("let carrier_steps = tune_arm.carrier_steps(", 1),
            ("crate::session::TxTarget::Yaesu1 => yaesu_ptt_flag.load(Ordering::Relaxed) || _yaesu.as_ref().is_some_and(|y| y.status_arc().lock().unwrap_or_else(|e| e.into_inner()).on_the_air()),", 1),
            ("crate::session::TxTarget::Yaesu2 => yaesu2_ptt_flag.load(Ordering::Relaxed) || _yaesu2.as_ref().is_some_and(|y| y.status_arc().lock().unwrap_or_else(|e| e.into_inner()).on_the_air()),", 1),
            // Each order to its own: the tuner of the start, the radio that tuned (`carrier_order`).
            ("match crate::amplitec_b::carrier_order(step) {", 1),
            ("if let Some(t) = tuners_now.iter().find(|t| t.slot_index() == tuner_slot) {\n                                            t.send_command(crate::tuner::TunerCmd::AbortTune);", 1),
            ("if let Some(y) = [&_yaesu, &_yaesu2][yaesu_slot].as_ref() {\n                                            y.send_command(crate::yaesu::YaesuCmd::TuneCarrierRestore);", 1),
            ("|slot| tuners_now.iter().find(|t| t.slot_index() == slot).map(|t| t.status().seen()).unwrap_or_default(),", 1),
            ("tune_arm.set_tune_watts(live_config.amplitec_tune_watts);", 1),
            // The clients grey port B's keys on the server's own word, in the Amplitec status only.
            ("b_on_air: amp.air().yaesu_on_b_on_the_air(),", 1),
            ("b_on_air: false,", 5),
        ] {
            assert_eq!(count(pat), n, "{pat}");
        }
        // B's StockCorner is the one of B's antenna, and only for the Yaesu that hangs on B.
        let b_for = &code[code.find("    fn b_tuner_for(").unwrap()..code.find("    fn b_tuner(&self)").unwrap()];
        for line in [
            "let slot = crate::amplitec_b::slot_of_target(target)?;",
            "if crate::amplitec_b::yaesu_slot_on_b(amp.air().b_radio()) != Some(slot) {\n            return None;",
            "crate::amplitec_b::tuner_on_b(amp, &self.tuners)",
        ] {
            assert_eq!(b_for.matches(line).count(), 1, "{line}");
        }
        // And the tick asks the same lookup: one place says which StockCorner is B's.
        assert_eq!(count("crate::amplitec_b::tuner_on_b("), 2, "the packets' and the tick's");
        assert_eq!(count("for_amplitec_pos(crate::amplitec_b::antenna(") + count("|on_b| tuners.for_amplitec_pos(on_b)"), 0, "no own lookup beside it");
        // Nor of A's: the network asks `tuner_for_a_tune` and looks up no position itself.
        assert_eq!(count("tuners.for_amplitec_pos("), 0, "A's choice is one function");
    }

    /// A second client's press and PTT while the first one's SDR press holds a tune: the first
    /// one's next packet is still refused. Each press waits for its own StockCorner: the first's (slot
    /// 2) over while the second's (slot 0) tunes tells the first only, then the second. Two presses on
    /// one slot are both told in the same tick. Twice.
    #[test]
    fn a_second_client_s_press_does_not_free_the_first_s_ptt() {
        let arm = TuneArm::default();
        let t = Instant::now();
        for pass in 0..2 {
            let t = t + Duration::from_secs(100) * pass;
            arm.press(me(1), t, true);
            assert_eq!(arm.sdr_claim(addr(1), t, Some(2)), OnSdrClaim::TuneAndRefuse, "pass {pass}");
            assert!(!arm.cancel(), "pass {pass}: nothing waits for a PTT, so the next press arms");
            arm.press(me(2), t, true);
            assert_eq!(arm.sdr_claim(addr(2), t, Some(0)), OnSdrClaim::TuneAndRefuse, "pass {pass}");
            assert_eq!(arm.sdr_claim(addr(1), t, Some(0)), OnSdrClaim::Refuse, "pass {pass}: the first one's next packet");
            let later = t + Duration::from_secs(2);
            arm.sdr_claim(addr(1), later, Some(0));
            arm.sdr_claim(addr(2), later, Some(0));
            arm.set_tuning(slots(&[0, 2]), later);
            assert!(arm.sdr_tunes_over(later).is_empty(), "pass {pass}: both tune");
            arm.set_tuning(slots(&[0]), later);
            assert_eq!(arm.sdr_tunes_over(later), vec![addr(1)], "pass {pass}: the first's own over, the second's tunes");
            arm.set_tuning(slots(&[]), later);
            assert_eq!(arm.sdr_tunes_over(later), vec![addr(2)], "pass {pass}: then the second's");
            arm.sdr_let_go(addr(1));
            assert_eq!(arm.sdr_claim(addr(2), later, Some(0)), OnSdrClaim::Refuse, "pass {pass}: the second one's still held");
            arm.sdr_let_go(addr(2));
            assert!(!arm.busy(), "pass {pass}");
            // Both on one slot: one over tells both.
            let t = later + Duration::from_secs(10);
            for n in [1, 2] {
                arm.press(me(n), t, true);
                assert_eq!(arm.sdr_claim(addr(n), t, Some(0)), OnSdrClaim::TuneAndRefuse, "pass {pass}: {n} on slot 0");
            }
            let later = t + Duration::from_secs(2);
            arm.sdr_claim(addr(1), later, Some(0));
            arm.sdr_claim(addr(2), later, Some(0));
            arm.set_tuning(slots(&[0]), later);
            assert!(arm.sdr_tunes_over(later).is_empty(), "pass {pass}: slot 0 tunes");
            arm.set_tuning(slots(&[]), later);
            assert_eq!(arm.sdr_tunes_over(later), vec![addr(1), addr(2)], "pass {pass}: both told at once");
            arm.sdr_let_go(addr(1));
            arm.sdr_let_go(addr(2));
            assert!(!arm.busy(), "pass {pass}: both on one slot let go");
        }
    }

    /// A press that started the tune of A is still the arm's once another takes the SDR: its packets
    /// are answered (no again, and no second tune) as long as it presses, past the two seconds the arm
    /// forgets a press it does not hear; a bystander's are not. Twice.
    #[test]
    fn a_press_that_started_a_tune_stays_refused_while_another_holds_the_sdr() {
        let arm = TuneArm::default();
        let t = Instant::now();
        // As the network builds it for the SDR: keyed while anyone holds it.
        let sdr = |holder: Option<u16>, by: u16| crate::tx_intake::Arrival { ptt: true, from_holder: holder == Some(by), keyed: holder.is_some(), stale: false, let_go_by_radio: false };
        for pass in 0..2u32 {
            let t = t + Duration::from_secs(100) * pass;
            arm.press(None, t, true);
            assert!(the_sdr_arm_may_answer(sdr(None, 1), arm.sdr_press_held(addr(1))), "pass {pass}");
            assert_eq!(arm.sdr_claim(addr(1), t, Some(0)), OnSdrClaim::TuneAndRefuse, "pass {pass}");
            // Client 2 takes the SDR: nothing waits any more, so it claims as always.
            assert_eq!(arm.sdr_claim(addr(2), t, Some(0)), OnSdrClaim::Claim, "pass {pass}");
            // Client 1 still presses, every half second, for five seconds.
            for step in 1..=10u32 {
                let now = t + Duration::from_millis(500) * step;
                arm.shown(now);
                assert!(the_sdr_arm_may_answer(sdr(Some(2), 1), arm.sdr_press_held(addr(1))), "pass {pass}, {step}: still the arm's");
                assert_eq!(arm.sdr_claim(addr(1), now, Some(0)), OnSdrClaim::Refuse, "pass {pass}, {step}: no again, no second tune");
                // And once no one holds the SDR (the other let go): still the arm's.
                assert!(the_sdr_arm_may_answer(sdr(None, 1), arm.sdr_press_held(addr(1))), "pass {pass}, {step}: no one holds it");
            }
            // Its late packet is not answered either: the arm answers a claim only.
            assert!(!the_sdr_arm_may_answer(crate::tx_intake::Arrival { stale: true, ..sdr(Some(2), 1) }, arm.sdr_press_held(addr(1))), "pass {pass}: a late one");
            // A bystander that started nothing is not the arm's.
            assert!(!the_sdr_arm_may_answer(sdr(Some(2), 3), arm.sdr_press_held(addr(3))), "pass {pass}");
            arm.sdr_let_go(addr(1));
            assert!(!arm.sdr_press_held(addr(1)), "pass {pass}: let go, it is no one's");
            assert!(!arm.busy(), "pass {pass}");
        }
    }

    /// A refusal while a StockCorner tunes is of a client on one transmitter: each said once, and
    /// a let-go of one leaves the other refused. Twice.
    #[test]
    fn a_refusal_while_tuning_is_per_transmitter() {
        let arm = TuneArm::default();
        let t0 = Instant::now();
        for pass in 0..2u32 {
            let t = t0 + Duration::from_secs(100) * pass;
            arm.tune_sent(t);
            assert_eq!(arm.tuning_claim(addr(1), TxTarget::Thetis, t, false), OnTuning::RefuseFirst, "pass {pass}: the SDR, said");
            assert_eq!(arm.tuning_claim(addr(1), TxTarget::Yaesu2, t, false), OnTuning::RefuseFirst, "pass {pass}: the FTX-1, said too");
            assert_eq!(arm.tuning_claim(addr(1), TxTarget::Yaesu2, t, false), OnTuning::Refuse, "pass {pass}: once");
            arm.tuning_let_go(addr(1), TxTarget::Thetis);
            assert_eq!(arm.tuning_claim(addr(1), TxTarget::Yaesu2, t, false), OnTuning::Refuse, "pass {pass}: the other stays refused");
            assert_eq!(arm.tuning_claim(addr(1), TxTarget::Thetis, t, false), OnTuning::RefuseFirst, "pass {pass}: a fresh press on the SDR, said again");
            arm.set_tuning(slots(&[]), t + Duration::from_secs(5));
            arm.tuning_let_go(addr(1), TxTarget::Thetis);
            arm.tuning_let_go(addr(1), TxTarget::Yaesu2);
            assert!(!arm.busy(), "pass {pass}: nothing left");
        }
    }

    /// The SDR press that started the tune of A is told it is let go once that tune is over, done
    /// or failed (no word within the grace): once, never while it tunes, while its packets keep coming
    /// as in the field, and it stays refused until it lets go. CW asks `tunes`: from the start on,
    /// not after. Four passes on one arm: two with a tune the tick sees, two with a start that never
    /// comes.
    #[test]
    fn the_sdr_press_of_the_tune_of_a_is_told_once_the_tune_is_over() {
        let arm = TuneArm::default();
        let t0 = Instant::now();
        for (pass, word) in [(0u32, true), (1, true), (2, false), (3, false)] {
            let t = t0 + Duration::from_secs(100) * pass;
            assert!(!arm.tunes(), "pass {pass}: no tune");
            arm.press(me(1), t, true);
            assert_eq!(arm.sdr_claim(addr(1), t, Some(0)), OnSdrClaim::TuneAndRefuse, "pass {pass}: starts the tune");
            // A tick before the start it asks for was sent: no tune yet, and not over.
            arm.set_tuning(slots(&[]), t);
            assert!(arm.sdr_tunes_over(t).is_empty(), "pass {pass}: not over before its start");
            arm.tune_sent(t);
            assert!(arm.tunes(), "pass {pass}: tuning from the start on, before the tick");
            arm.set_tuning(slots(if word { &[0] } else { &[] }), t + Duration::from_millis(100));
            assert!(arm.sdr_tunes_over(t + Duration::from_millis(100)).is_empty(), "pass {pass}: within the grace or tuning");
            // The press is held as in the field: each of its packets comes again, so its last
            // packet is always new and only its start is old.
            for ms in (500..=4000).step_by(500) {
                assert_eq!(arm.sdr_claim(addr(1), t + Duration::from_millis(ms), Some(0)), OnSdrClaim::Refuse, "pass {pass}, {ms} ms: held, refused");
                if word && ms == 3000 {
                    arm.set_tuning(slots(&[0]), t + Duration::from_secs(3));
                    assert!(arm.sdr_tunes_over(t + Duration::from_secs(3)).is_empty(), "pass {pass}: tuning");
                }
            }
            arm.set_tuning(slots(&[]), t + Duration::from_secs(4));
            assert!(!arm.tunes(), "pass {pass}: over");
            assert_eq!(arm.sdr_tunes_over(t + Duration::from_secs(4)), vec![addr(1)], "pass {pass}: told, its last packet just now");
            assert!(arm.sdr_tunes_over(t + Duration::from_secs(4)).is_empty(), "pass {pass}: once");
            assert_eq!(arm.sdr_claim(addr(1), t + Duration::from_secs(4), Some(0)), OnSdrClaim::Refuse, "pass {pass}: still pressed: refused");
            arm.sdr_let_go(addr(1));
            assert!(!arm.sdr_press_held(addr(1)), "pass {pass}: let go");
            assert!(!arm.busy(), "pass {pass}: nothing left");
        }
    }

    /// The SDR press's tune of A waits for the StockCorner its start went to only: told once that one
    /// is over while another still tunes (a tune on B), and not while it tunes and the other is
    /// idle. A new PTT stays refused while any tunes, and CW too. Twice on one arm, each way once.
    #[test]
    fn the_sdr_press_waits_for_the_stockcorner_it_went_to_only() {
        let arm = TuneArm::default();
        let t0 = Instant::now();
        for pass in 0..2u32 {
            let t = t0 + Duration::from_secs(100) * pass;
            arm.press(me(1), t, true);
            assert_eq!(arm.sdr_claim(addr(1), t, Some(0)), OnSdrClaim::TuneAndRefuse, "pass {pass}: starts the tune");
            arm.tune_sent(t);
            let later = t + Duration::from_secs(2);
            // A's tunes, the other not: not over.
            assert_eq!(arm.sdr_claim(addr(1), later, Some(0)), OnSdrClaim::Refuse, "pass {pass}");
            arm.set_tuning(slots(&[0]), later);
            assert!(arm.sdr_tunes_over(later).is_empty(), "pass {pass}: A's tunes");
            // A's done, another still tunes: told, and the rest stays as while tuning.
            let done = t + Duration::from_secs(3);
            assert_eq!(arm.sdr_claim(addr(1), done, Some(0)), OnSdrClaim::Refuse, "pass {pass}");
            arm.set_tuning(slots(&[1]), done);
            assert_eq!(arm.sdr_tunes_over(done), vec![addr(1)], "pass {pass}: told while B still tunes");
            assert!(arm.tunes(), "pass {pass}: CW still refused, B tunes");
            assert_eq!(arm.tuning_claim(addr(2), TxTarget::Thetis, done, false), OnTuning::RefuseFirst, "pass {pass}: a new PTT refused while B tunes");
            arm.tuning_let_go(addr(2), TxTarget::Thetis);
            arm.sdr_let_go(addr(1));
            arm.set_tuning(slots(&[]), t + Duration::from_secs(5));
            assert!(!arm.busy(), "pass {pass}: all over");
        }
    }

    /// A turned to another antenna during the SDR press's tune: the press still waits for the
    /// StockCorner its start went to (slot 2), not for the one on A's antenna of now (slot 0), and
    /// is told once its own is over, also while the other one tunes. Twice on one arm.
    #[test]
    fn the_sdr_press_waits_for_its_stockcorner_when_a_turns_meanwhile() {
        let arm = TuneArm::default();
        let t0 = Instant::now();
        for pass in 0..2u32 {
            let t = t0 + Duration::from_secs(100) * pass;
            arm.press(me(1), t, true);
            assert_eq!(arm.sdr_claim(addr(1), t, Some(2)), OnSdrClaim::TuneAndRefuse, "pass {pass}: the tune goes to slot 2");
            arm.tune_sent(t);
            let later = t + Duration::from_secs(2);
            assert_eq!(arm.sdr_claim(addr(1), later, Some(0)), OnSdrClaim::Refuse, "pass {pass}: held, A turned");
            // Its own tunes, A's antenna of now has an idle one: not over.
            arm.set_tuning(slots(&[2]), later);
            assert!(arm.sdr_tunes_over(later).is_empty(), "pass {pass}: its StockCorner still tunes");
            // Its own done while the one on A's antenna of now tunes: told.
            let done = t + Duration::from_secs(3);
            assert_eq!(arm.sdr_claim(addr(1), done, Some(0)), OnSdrClaim::Refuse, "pass {pass}");
            arm.set_tuning(slots(&[0]), done);
            assert_eq!(arm.sdr_tunes_over(done), vec![addr(1)], "pass {pass}: its own over, told");
            assert!(arm.sdr_tunes_over(done).is_empty(), "pass {pass}: once");
            assert_eq!(arm.tuning_claim(addr(2), TxTarget::Thetis, done, false), OnTuning::RefuseFirst, "pass {pass}: a new PTT refused while another tunes");
            arm.tuning_let_go(addr(2), TxTarget::Thetis);
            arm.sdr_let_go(addr(1));
            arm.set_tuning(slots(&[]), t + Duration::from_secs(5));
            assert!(!arm.busy(), "pass {pass}: all over");
        }
    }

    /// A new PTT while a StockCorner tunes is refused, the first packet said, and refused until it
    /// lets go, also once the tune is over; the press the tune is of passes; a press no packet came
    /// for is forgotten. From a start sent on, before the tick reads it. Twice.
    #[test]
    fn a_new_ptt_while_a_stockcorner_tunes_is_refused_until_it_lets_go() {
        let arm = TuneArm::default();
        let t0 = Instant::now();
        for pass in 0..2u32 {
            let t = t0 + Duration::from_secs(100) * pass;
            assert_eq!(arm.tuning_claim(addr(1), TxTarget::Thetis, t, false), OnTuning::Pass, "pass {pass}: no tune");
            arm.tune_sent(t);
            assert!(arm.busy(), "pass {pass}: the gate runs");
            assert!(!arm.waits(), "pass {pass}: but nothing waits for the key");
            assert_eq!(arm.tuning_claim(addr(1), TxTarget::Thetis, t, false), OnTuning::RefuseFirst, "pass {pass}: a start just sent");
            assert_eq!(arm.tuning_claim(addr(2), TxTarget::Thetis, t, true), OnTuning::Pass, "pass {pass}: the press the tune is of");
            // The tick: within the grace without the word, then tuning, then over.
            arm.set_tuning(slots(&[]), t + TUNE_START_GRACE - Duration::from_millis(1));
            assert_eq!(arm.tuning_claim(addr(3), TxTarget::Thetis, t + Duration::from_millis(500), false), OnTuning::RefuseFirst, "pass {pass}: still starting");
            assert_eq!(arm.tuning_claim(addr(1), TxTarget::Thetis, t + Duration::from_millis(1500), false), OnTuning::Refuse, "pass {pass}: its next packet");
            arm.set_tuning(slots(&[0]), t + Duration::from_secs(2));
            for step in 0..4u32 {
                let now = t + Duration::from_secs(2) + Duration::from_millis(500) * step;
                arm.shown(now);
                assert_eq!(arm.tuning_claim(addr(1), TxTarget::Thetis, now, false), OnTuning::Refuse, "pass {pass}, {step}: said once");
            }
            arm.set_tuning(slots(&[]), t + Duration::from_secs(5));
            arm.shown(t + Duration::from_secs(5));
            assert_eq!(arm.tuning_claim(addr(1), TxTarget::Thetis, t + Duration::from_secs(5), false), OnTuning::Refuse, "pass {pass}: over, still pressed: refused");
            assert_eq!(arm.tuning_claim(addr(4), TxTarget::Thetis, t + Duration::from_secs(5), false), OnTuning::Pass, "pass {pass}: a fresh press after the tune");
            arm.tuning_let_go(addr(1), TxTarget::Thetis);
            assert_eq!(arm.tuning_claim(addr(1), TxTarget::Thetis, t + Duration::from_secs(5), false), OnTuning::Pass, "pass {pass}: let go, then a fresh press");
            // Address 3 went silent: forgotten after the two seconds.
            arm.shown(t + Duration::from_secs(5));
            assert!(!arm.busy(), "pass {pass}: nothing left");
        }
    }

    /// What the tuner's packet says beside its state, every way.
    #[test]
    fn the_tuner_packet_says_the_grey_key_and_whose_ptt_tunes() {
        use sdr_remote_core::protocol::{TuneAt, TunerShows};
        let at_a = |sdr| Some(TuneAt { sdr, yaesu: None });
        let shows = |a_no_tuner, tune_ptt, tune_at| TunerShows { a_no_tuner, tune_ptt, tune_at };
        // (A has a StockCorner, B's tune shown, the Yaesu whose tune is not over, A's StockCorner tunes, B's slot)
        assert_eq!(tuner_shows(true, false, None, false, None), shows(false, None, at_a(true)));
        assert_eq!(tuner_shows(true, false, None, true, None), shows(false, Some(0), at_a(true)), "A tunes: Thetis's carrier");
        assert_eq!(tuner_shows(false, false, None, false, None), shows(true, None, at_a(false)), "A has none: grey, and nowhere");
        assert_eq!(tuner_shows(false, true, None, false, None), shows(false, None, at_a(false)), "B's tune shown: B's state");
        assert_eq!(tuner_shows(false, true, Some(TxTarget::Yaesu2), false, None), shows(false, Some(2), at_a(false)));
        assert_eq!(tuner_shows(true, true, Some(TxTarget::Yaesu1), true, None), shows(false, Some(1), at_a(true)), "the Yaesu's tune first");
        assert_eq!(tuner_shows(true, true, None, true, None), shows(false, None, at_a(true)), "A's state is not shown: no Thetis");
        // Where the key goes: by the Yaesu on B, by its slot plus one; by both when both have one.
        let at = |sdr, yaesu| Some(TuneAt { sdr, yaesu });
        assert_eq!(tuner_shows(false, false, None, false, Some(1)).tune_at, at(false, Some(2)), "only B's: by Yaesu 2 alone");
        assert_eq!(tuner_shows(false, false, None, false, Some(0)).tune_at, at(false, Some(1)), "only B's: by Yaesu 1 alone");
        assert_eq!(tuner_shows(true, false, None, false, Some(1)).tune_at, at(true, Some(2)), "both");
    }

    /// A Yaesu's PTT shows "Tune" from the PTT that decided its tune until that tune is over. Twice.
    #[test]
    fn a_yaesu_shows_its_tune_until_it_is_over() {
        let arm = TuneArm::default();
        let t0 = Instant::now();
        for pass in 0..2u64 {
            let t = t0 + Duration::from_secs(100 * pass);
            let start = pass + 1;
            assert_eq!(arm.shown(t).yaesu_tune, None, "pass {pass}");
            set_for_tune(&arm, t, start);
            assert_eq!(arm.shown(t).yaesu_tune, Some(TxTarget::Yaesu1), "pass {pass}: it waits for its answer");
            arm.radio_claim(TxTarget::Yaesu1, addr(1), t, true, acked(start));
            steps(&arm, t, true, acked(start));
            assert_eq!(arm.shown(t).yaesu_tune, Some(TxTarget::Yaesu1), "pass {pass}: keyed, tuning");
            let done = TuneSeen { acked: start, ended: start };
            steps(&arm, t + Duration::from_secs(1), true, done);
            assert_eq!(arm.shown(t + Duration::from_secs(1)).yaesu_tune, None, "pass {pass}: over");
            steps(&arm, t + Duration::from_secs(2), false, done);
        }
    }

    /// While a Yaesu waits for the StockCorner's answer, another client's packets for that radio,
    /// with the flag or without, neither key it nor end the wait. Twice.
    #[test]
    fn another_client_s_packet_does_not_end_the_wait() {
        let arm = TuneArm::default();
        let t = Instant::now();
        for pass in 0..2 {
            arm.press(me(1), t, true);
            assert_eq!(arm.radio_claim(TxTarget::Yaesu1, addr(1), t, true, NOTHING), OnClaim::PressAndWait, "pass {pass}");
            arm.tune_started(TxTarget::Yaesu1, 1, 0);
            assert!(!arm.radio_let_go(TxTarget::Yaesu1, addr(2)), "pass {pass}: another client's let-go");
            assert_eq!(arm.radio_claim(TxTarget::Yaesu1, addr(2), t, true, acked(1)), OnClaim::Wait, "pass {pass}: another client's PTT");
            assert!(arm.holds(TxTarget::Yaesu1), "pass {pass}: still held");
            assert_eq!(arm.radio_claim(TxTarget::Yaesu1, addr(1), t, true, acked(1)), OnClaim::KeyAnswered, "pass {pass}");
        }
    }

    /// A Yaesu set for its tune, from its PTT on: (pressed, start number, tuner slot).
    fn set_for_tune(arm: &TuneArm, t: Instant, start: u64) {
        arm.press(me(1), t, true);
        assert_eq!(arm.radio_claim(TxTarget::Yaesu1, addr(1), t, true, NOTHING), OnClaim::PressAndWait);
        arm.tune_started(TxTarget::Yaesu1, start, 3);
    }

    fn steps(arm: &TuneArm, t: Instant, keyed: bool, seen: TuneSeen) -> Vec<CarrierStep> {
        arm.carrier_steps(t, |target| keyed && target == TxTarget::Yaesu1, |slot| if slot == 3 { seen } else { NOTHING })
    }

    /// Keyed for its tune, the tune over: its PTT let go by the server, once, and put back once it
    /// is not keyed. Twice.
    #[test]
    fn a_yaesu_is_put_back_after_its_tune_and_its_ptt() {
        let arm = TuneArm::default();
        let t0 = Instant::now();
        for pass in 0..2u64 {
            let t = t0 + Duration::from_secs(60 * pass);
            let start = pass + 1;
            set_for_tune(&arm, t, start);
            assert_eq!(steps(&arm, t, false, NOTHING), vec![], "pass {pass}: still waits for the answer");
            let over_unanswered = TuneSeen { acked: 0, ended: start };
            assert_eq!(steps(&arm, t + CARRIER_GAP, false, over_unanswered), vec![], "pass {pass}: still waits, its tune over: nothing while it waits");
            assert_eq!(arm.radio_claim(TxTarget::Yaesu1, addr(1), t, true, acked(start)), OnClaim::KeyAnswered);
            assert_eq!(steps(&arm, t + Duration::from_secs(1), true, acked(start)), vec![], "pass {pass}: keyed, tuning");
            let done = TuneSeen { acked: start, ended: start };
            assert_eq!(steps(&arm, t + Duration::from_secs(5), true, done), vec![CarrierStep::Release(TxTarget::Yaesu1)], "pass {pass}: done, still keyed: let go");
            assert_eq!(steps(&arm, t + Duration::from_millis(5200), true, done), vec![], "pass {pass}: let go once");
            assert_eq!(steps(&arm, t + Duration::from_secs(6), false, done), vec![CarrierStep::Restore(TxTarget::Yaesu1)], "pass {pass}: then put back");
            assert_eq!(steps(&arm, t + Duration::from_secs(7), false, done), vec![], "pass {pass}: once");
        }
    }

    /// Let go while its StockCorner still tunes: the tune is let go, once, and the radio put back
    /// when that tune is over.
    #[test]
    fn a_let_go_while_it_tunes_ends_the_tune_then_puts_back() {
        let arm = TuneArm::default();
        let t = Instant::now();
        set_for_tune(&arm, t, 1);
        arm.radio_claim(TxTarget::Yaesu1, addr(1), t, true, acked(1));
        assert_eq!(steps(&arm, t, true, acked(1)), vec![]);
        let abort = CarrierStep::Abort { target: TxTarget::Yaesu1, tuner_slot: 3 };
        assert_eq!(steps(&arm, t + Duration::from_secs(2), false, acked(1)), vec![abort]);
        assert_eq!(steps(&arm, t + Duration::from_secs(3), false, acked(1)), vec![], "asked once");
        assert_eq!(steps(&arm, t + Duration::from_secs(3), false, TuneSeen { acked: 1, ended: 1 }), vec![CarrierStep::Restore(TxTarget::Yaesu1)]);
    }

    /// Never keyed (a let-go before the answer, a refused claim, a wait no packet came for): put
    /// back once its tune is over and a second went by; not in the step between the wait's end and
    /// its key, even with the tune already over (the tuner not ready).
    #[test]
    fn a_yaesu_never_keyed_is_put_back_after_a_gap() {
        let arm = TuneArm::default();
        let t = Instant::now();
        set_for_tune(&arm, t, 1);
        let failed = TuneSeen { acked: 0, ended: 1 };
        assert_eq!(arm.radio_claim(TxTarget::Yaesu1, addr(1), t, true, failed), OnClaim::LetGoFailed);
        assert_eq!(steps(&arm, t, false, failed), vec![], "its key may be on its way");
        assert_eq!(steps(&arm, t + Duration::from_millis(500), true, failed), vec![CarrierStep::Release(TxTarget::Yaesu1)], "a key that came after all is let go");
        assert_eq!(steps(&arm, t + Duration::from_millis(600), false, failed), vec![CarrierStep::Restore(TxTarget::Yaesu1)], "let go");
        set_for_tune(&arm, t, 2);
        assert!(arm.radio_let_go(TxTarget::Yaesu1, addr(1)));
        assert_eq!(steps(&arm, t, false, TuneSeen { acked: 0, ended: 1 }), vec![], "its tune not over yet");
        let over = TuneSeen { acked: 0, ended: 2 };
        assert_eq!(steps(&arm, t + Duration::from_millis(900), false, over), vec![]);
        assert_eq!(steps(&arm, t + CARRIER_GAP, false, over), vec![CarrierStep::Restore(TxTarget::Yaesu1)]);
    }

    /// A tune that never says it is over: its PTT let go after `CARRIER_AT_MOST`, put back never while
    /// keyed; then at the first tick it is not. Twice.
    #[test]
    fn a_yaesu_is_put_back_at_most_after_a_while() {
        let arm = TuneArm::default();
        let t0 = Instant::now();
        for pass in 0..2u64 {
            let t = t0 + Duration::from_secs(100 * pass);
            set_for_tune(&arm, t, pass + 1);
            arm.radio_claim(TxTarget::Yaesu1, addr(1), t, true, acked(pass + 1));
            assert_eq!(steps(&arm, t + CARRIER_AT_MOST - Duration::from_millis(1), true, acked(pass + 1)), vec![]);
            assert_eq!(steps(&arm, t + CARRIER_AT_MOST, true, acked(pass + 1)), vec![CarrierStep::Release(TxTarget::Yaesu1)], "pass {pass}: not put back while it transmits, its PTT let go");
            assert_eq!(steps(&arm, t + CARRIER_AT_MOST + Duration::from_secs(10), true, acked(pass + 1)), vec![], "pass {pass}: nothing more while it does");
            let let_go = t + CARRIER_AT_MOST + Duration::from_secs(11);
            assert_eq!(steps(&arm, let_go, false, acked(pass + 1)), vec![CarrierStep::Restore(TxTarget::Yaesu1)], "pass {pass}: at once when it does not");
            assert_eq!(steps(&arm, let_go, false, acked(pass + 1)), vec![], "pass {pass}: once");
        }
        assert!(CARRIER_AT_MOST > ARMED_FOR + Duration::from_secs(30), "the wait for a PTT and the longest tune");
    }

    /// A second client's PTT on a radio that transmits for another answers nothing (no FM, no
    /// press); a free radio's claim and the holder's first press do. For the SDR, whose `keyed` is
    /// `from_holder`, a claim is enough.
    #[test]
    fn the_arm_answers_no_one_on_a_transmission_that_is_another_s() {
        let at = |ptt, from_holder, keyed| crate::tx_intake::Arrival { ptt, from_holder, keyed, stale: false, let_go_by_radio: false };
        assert!(!the_arm_may_answer(at(true, false, true)), "a bystander while the radio transmits for its holder");
        // The SDR's as the network builds it: keyed while anyone holds it.
        let sdr = |ptt, holder: Option<u16>, by: u16| at(ptt, holder == Some(by), holder.is_some());
        assert!(!the_arm_may_answer(sdr(true, Some(1), 2)), "a bystander while another holds the SDR");
        assert!(the_arm_may_answer(sdr(true, None, 2)), "the SDR held by no one");
        assert!(!the_arm_may_answer(sdr(true, Some(2), 2)), "the SDR's holder: its packet plays");
        assert!(the_arm_may_answer(at(true, false, false)), "a free radio");
        assert!(the_arm_may_answer(at(true, true, false)), "the holder, not keyed yet");
        assert!(!the_arm_may_answer(at(true, true, true)), "the holder's packet plays");
        assert!(!the_arm_may_answer(at(false, true, true)), "a release");
        assert!(!the_arm_may_answer(crate::tx_intake::Arrival { stale: true, ..at(true, false, false) }), "a stale packet");
        assert!(!the_arm_may_answer(crate::tx_intake::Arrival { let_go_by_radio: true, ..at(true, false, false) }), "let go by the radio");
    }

    /// A Yaesu that may not start, or says it transmits on its own (its microphone, a CW run), keeps
    /// the arm off: nothing is set over that transmission. Our own key alone (`ptt_commanded`) does not.
    #[test]
    fn a_radio_that_transmits_by_itself_keeps_the_arm_off() {
        let mut s = crate::yaesu::YaesuState::default();
        s.connected = true;
        assert!(!the_radio_keeps_the_arm_off(&s), "a free radio");
        s.ptt_commanded = true;
        assert!(!the_radio_keeps_the_arm_off(&s), "our own key is not the radio's word");
        s.ptt_commanded = false;
        s.tx_active = true;
        assert!(the_radio_keeps_the_arm_off(&s), "on its own microphone");
        s.tx_active = false;
        s.cw_keyed_at = Some(Instant::now());
        assert!(the_radio_keeps_the_arm_off(&s), "a CW run");
        s.cw_keyed_at = None;
        assert!(!the_radio_keeps_the_arm_off(&s), "free again");
        s.on_rx_only_antenna = true;
        assert!(the_radio_keeps_the_arm_off(&s), "a receive-only antenna");
    }

    /// Each carrier step to its own: the tuner of its start, the Yaesu that tuned; none for the SDR.
    #[test]
    fn each_carrier_order_goes_to_its_own() {
        assert_eq!(carrier_order(CarrierStep::Abort { target: TxTarget::Yaesu2, tuner_slot: 3 }), Some(CarrierOrder::LetTuneGo { tuner_slot: 3 }));
        assert_eq!(carrier_order(CarrierStep::Abort { target: TxTarget::Yaesu1, tuner_slot: 0 }), Some(CarrierOrder::LetTuneGo { tuner_slot: 0 }));
        assert_eq!(carrier_order(CarrierStep::Restore(TxTarget::Yaesu1)), Some(CarrierOrder::PutBack { yaesu_slot: 0 }));
        assert_eq!(carrier_order(CarrierStep::Restore(TxTarget::Yaesu2)), Some(CarrierOrder::PutBack { yaesu_slot: 1 }));
        assert_eq!(carrier_order(CarrierStep::Restore(TxTarget::Thetis)), None);
        assert_eq!(carrier_order(CarrierStep::Release(TxTarget::Yaesu1)), Some(CarrierOrder::LetGo { yaesu_slot: 0 }));
        assert_eq!(carrier_order(CarrierStep::Release(TxTarget::Yaesu2)), Some(CarrierOrder::LetGo { yaesu_slot: 1 }));
        assert_eq!(carrier_order(CarrierStep::Release(TxTarget::Thetis)), None);
        for slot in 0..2 {
            assert_eq!(slot_of_target(target_of_slot(slot)), Some(slot));
        }
        assert_eq!(slot_of_target(TxTarget::Thetis), None);
    }

    /// The server's screen and its macros: a press and an abort go to the network loop as they are,
    /// and the key is busy while the arm waits. Twice.
    #[test]
    fn the_tune_key_asks_what_it_is_told_and_is_busy_while_the_arm_waits() {
        let (asks, mut asked) = tokio::sync::mpsc::unbounded_channel();
        let arm = std::sync::Arc::new(TuneArm::default());
        let (cat, _cat_rx) = tokio::sync::mpsc::channel(1);
        let tuners = std::sync::Arc::new(crate::tuner::Tuners::new(&[], cat, None, None));
        let key = TuneKey::new(asks, arm.clone(), tuners);
        for pass in 0..2 {
            key.press();
            assert_eq!(asked.try_recv().ok(), Some(TuneAsk::Press), "pass {pass}");
            key.abort();
            assert_eq!(asked.try_recv().ok(), Some(TuneAsk::Abort), "pass {pass}: an abort is an abort");
            assert!(asked.try_recv().is_err(), "pass {pass}: one ask each");
            assert!(!key.busy(), "pass {pass}: nothing waits");
            assert_eq!(arm.press(None, Instant::now(), true), Press::Armed);
            assert!(key.busy(), "pass {pass}: it waits for a PTT");
            assert!(arm.cancel());
            assert!(!key.busy(), "pass {pass}");
        }
        // The server's screen reads the key for both its buttons, and the macro waits on it.
        let screen = sdr_remote_core::source_text::production_code(include_str!("ui/tuner.rs"));
        assert_eq!(screen.matches("let busy = tune_key.is_some_and(|key| key.busy());").count(), 1);
        assert_eq!(screen.matches("let can_start = tune_key.is_some()\n            && !busy\n            && status.connected").count(), 1, "on the Tune button itself");
        assert_eq!(screen.matches("let abort_enabled = busy;").count(), 1);
        let macros = sdr_remote_core::source_text::production_code(include_str!("macros.rs"));
        assert_eq!(macros.matches("if !key.busy() {\n                                        // Done (ok, timeout, aborted, or no PTT came)\n                                        break;").count(), 1);
        // And busy while a StockCorner tunes, not only while the arm waits: a test in this file
        // cannot set a tuner tuning (its instance opens a board; `tuner.rs` tests `tuning_slots`),
        // so the rule is read.
        let here = sdr_remote_core::source_text::production_code(include_str!("amplitec_b.rs"));
        assert_eq!(here.matches("self.arm.waits() || !self.tuners.tuning_slots().is_empty()").count(), 1);
    }

    /// The tune power: the default until the server's setting is read, then that.
    #[test]
    fn the_tune_power_is_the_setting() {
        let arm = TuneArm::default();
        assert_eq!(arm.tune_watts(), 12);
        arm.set_tune_watts(25);
        assert_eq!(arm.tune_watts(), 25);
    }

    /// A wait for the answer that no packet ended (the link went) is forgotten.
    #[test]
    fn a_wait_no_packet_ended_is_forgotten() {
        let arm = TuneArm::default();
        let t = Instant::now();
        arm.press(me(1), t, true);
        arm.radio_claim(TxTarget::Yaesu1, addr(1), t, true, NOTHING);
        assert!(arm.shown(t + Duration::from_secs(1)).waiting);
        let gone = arm.shown(t + HELD_FORGOTTEN_AFTER);
        assert!(!gone.waiting && gone.port_b);
        assert_eq!(gone.dropped, Some(TxTarget::Yaesu1), "its tune is let go");
        assert_eq!(arm.shown(t + HELD_FORGOTTEN_AFTER).dropped, None, "once");
        assert!(!arm.busy());
        // The SDR's press likewise, counted from its last packet.
        arm.press(me(1), t, true);
        assert_eq!(arm.sdr_claim(addr(1), t, Some(0)), OnSdrClaim::TuneAndRefuse);
        assert!(!arm.shown(t).port_b, "A's tuner is shown again");
        assert_eq!(arm.sdr_claim(addr(1), t + Duration::from_secs(1), Some(0)), OnSdrClaim::Refuse);
        arm.shown(t + Duration::from_millis(2999));
        assert!(arm.busy(), "its last packet was a second ago");
        arm.shown(t + Duration::from_secs(3));
        assert!(!arm.busy(), "no packet for two seconds");
        assert_eq!(arm.sdr_claim(addr(1), t + Duration::from_secs(3), Some(0)), OnSdrClaim::Claim);
    }
}
