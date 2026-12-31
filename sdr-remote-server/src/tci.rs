// SPDX-License-Identifier: GPL-2.0-or-later

#![allow(dead_code)]

use std::collections::{HashSet, VecDeque};
use sdr_remote_core::dev_info;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Instant;

use futures_util::{SinkExt, StreamExt};
use log::{debug, info, warn};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;

use crate::tci_parser::*;

/// The samples per receive audio message ThetisLink asks the radio software
/// for (`AUDIO_STREAM_SAMPLES`), and how many messages each receive audio queue
/// holds: 64 of 960 at 48 kHz is 1.3 s. Nothing makes the source keep to the
/// size it was asked, so the first message of each receiver says what it is.
pub(crate) const RX_AUDIO_SAMPLES_ASKED: usize = 960;
const RX_AUDIO_QUEUE_MESSAGES: usize = 64;

/// The audio message sizes one receiver has sent on this connection. Each
/// size is said once, the first time it comes; a source that alternates
/// between sizes it has sent before says nothing more. After a new size
/// other than the one asked (a warning), the first return to the size asked
/// is said too, so the warning is not the last word on a source that went
/// back. A source that keeps alternating after that says nothing more: the
/// two lines already say it does both.
#[derive(Debug, Default)]
struct RxAudioSizes {
    seen: Vec<usize>,
    off: bool,
}

/// What a message's size has to say.
#[derive(Debug, PartialEq, Eq)]
enum RxAudioSize {
    /// The first message of the connection.
    First(usize),
    /// A size this connection had not sent before.
    New(usize),
    /// Back at the size asked after another.
    Back,
}

/// More distinct sizes than this are not kept (nor said): a source that
/// sends that many has said what it does.
const RX_AUDIO_SIZES_KEPT: usize = 16;

impl RxAudioSizes {
    fn note(&mut self, samples: usize) -> Option<RxAudioSize> {
        if self.seen.is_empty() {
            self.seen.push(samples);
            return Some(RxAudioSize::First(samples));
        }
        if !self.seen.contains(&samples) {
            if self.seen.len() >= RX_AUDIO_SIZES_KEPT {
                return None;
            }
            self.seen.push(samples);
            self.off = samples != RX_AUDIO_SAMPLES_ASKED;
            return Some(RxAudioSize::New(samples));
        }
        if samples == RX_AUDIO_SAMPLES_ASKED && self.off {
            self.off = false;
            return Some(RxAudioSize::Back);
        }
        None
    }
}

/// The line for a receiver's audio message size: the size, and the time the
/// queue holds with messages of that size. The first message is `Info`
/// whatever its size (hpsdr-rs sends one of 2048 before the request takes
/// effect); a new size later on that is not the one asked is `Warn`.
fn rx_audio_size_line(rx: &str, news: &RxAudioSize, rate: u32) -> (log::Level, String) {
    let samples = match *news {
        RxAudioSize::First(n) | RxAudioSize::New(n) => n,
        RxAudioSize::Back => RX_AUDIO_SAMPLES_ASKED,
    };
    let rate = rate.max(1) as usize;
    let ms = samples * 1000 / rate;
    let queue_ms = samples * RX_AUDIO_QUEUE_MESSAGES * 1000 / rate;
    let asked = samples == RX_AUDIO_SAMPLES_ASKED;
    let tail = if asked {
        format!("as asked; the queue holds {queue_ms} ms")
    } else {
        format!("not the {RX_AUDIO_SAMPLES_ASKED} asked; the queue of {RX_AUDIO_QUEUE_MESSAGES} holds {queue_ms} ms")
    };
    match *news {
        RxAudioSize::First(_) => (log::Level::Info, format!("TCI {rx} audio: {samples} samples per message ({ms} ms), {tail}")),
        RxAudioSize::New(_) => (
            if asked { log::Level::Info } else { log::Level::Warn },
            format!("TCI {rx} audio: a new message size, {samples} samples ({ms} ms), {tail}"),
        ),
        RxAudioSize::Back => (log::Level::Info, format!("TCI {rx} audio: back to {samples} samples per message ({ms} ms), {tail}")),
    }
}

/// Count a TX audio chunk the reader's queue refused; the line to say on the
/// first, every fiftieth, and a change of reason. The count and the reason
/// live in `TciConnection` and go on across TCI connections.
fn tx_audio_refused<T>(dropped: &mut u64, last_gone: &mut bool, e: &mpsc::error::TrySendError<T>) -> Option<String> {
    *dropped += 1;
    let n = *dropped;
    let gone = matches!(e, mpsc::error::TrySendError::Closed(_));
    let changed = std::mem::replace(last_gone, gone) != gone;
    (n == 1 || n % 50 == 0 || changed).then(|| format!("TX audio to Thetis dropped ({}): {} chunk(s) so far", drop_reason(e), n))
}

/// Why a frame could not go to its loop (build 151). Both lose the frame, but
/// "queue full" is a loop that fell behind and "gone" is a loop that is not
/// running at all - the first is a load question, the second a fault, and the
/// line used to call both "queue full".
fn drop_reason<T>(e: &mpsc::error::TrySendError<T>) -> &'static str {
    crate::queue_report::reason(e, "the receive loop is gone")
}

/// Size of the TX audio ring buffer (samples at 48kHz, 1 s)
const TX_RING_CAPACITY: usize = 48000;

/// Default TCI address
const DEFAULT_TCI_ADDR: &str = "127.0.0.1:40001";

/// TCI connection that replaces CatConnection.
/// Connects to Thetis TCI WebSocket, receives push-based state updates,
/// audio streams, and IQ data. Sends commands and TX audio.
pub struct TciConnection {
    addr: String,
    enabled: bool,
    /// Channel to send text commands to the WebSocket writer task
    cmd_tx: Option<mpsc::Sender<String>>,
    /// Channel to send binary frames (TX audio) to the WebSocket writer task
    bin_tx: Option<mpsc::Sender<Vec<u8>>>,
    /// Channel to receive parsed text notifications from the reader task
    notify_rx: Option<mpsc::Receiver<TciNotification>>,
    /// Whether WebSocket is connected
    connected: bool,
    /// Connection attempt tracking
    last_connect_attempt: Instant,

    // --- Radio state (same fields as CatConnection) ---
    pub vfo_a_freq: u64,
    pub vfo_a_mode: u8,
    /// The mode last asked of Thetis for VFO A, and when (build 244): a filter
    /// right after a mode change is checked against it (`mode_for_filter`).
    pub asked_mode_a: Option<(u8, Instant)>,
    pub smeter_window: VecDeque<f32>,
    /// Direct dBm value from TCI _ex format (bypasses window averaging).
    /// This is the "Avg" source - the default S-meter value (true-mean detector).
    pub smeter_direct_dbm: Option<f32>,
    /// Sig source dBm (peak-hold detector, ~100 ms decay). `_ex` format only.
    pub smeter_sig_dbm: Option<f32>,
    /// MaxBin source dBm (single highest FFT bin). _ex format only.
    pub smeter_peakbin_dbm: Option<f32>,
    pub power_on: bool,
    pub tx_profile: u8,
    pub nr_level: u8,
    pub anf_on: bool,
    pub drive_level: u8,
    pub rx_af_gain: u8,
    pub tx_active: bool,
    fwd_power: PowerHold,
    pub swr: f32,
    pub filter_low_hz: i32,
    pub filter_high_hz: i32,
    pub ctun: bool,
    /// Per-RX CTUN state cache, filled via TCI `rx_ctun_ex` push notifications.
    /// `ctun` (above) is for RX1 (legacy field name); `ctun_rx2` for RX2.
    /// TL2-1 ctun-auto-recenter uses these to check on a VFO-event whether CTUN is ON
    /// - if not, force ZZCN1/ZZCO1 first.
    pub ctun_rx2: bool,
    /// DDS center frequency per receiver (from TCI DDS notification)
    pub dds_freq: [u64; 2],
    // RX2 / VFO-B state
    pub vfo_b_freq: u64,
    pub vfo_b_mode: u8,
    /// As `asked_mode_a`, for VFO B.
    pub asked_mode_b: Option<(u8, Instant)>,
    pub rx2_af_gain: u8,
    /// What RX1 and RX2's volume did, for one log line once it stands still.
    pub(crate) volume_trail: [VolumeTrail; 2],
    pub smeter_rx2_window: VecDeque<f32>,
    /// RX2 Avg source dBm (mirror of smeter_direct_dbm for RX1).
    pub smeter_rx2_direct_dbm: Option<f32>,
    /// RX2 Sig source dBm.
    pub smeter_rx2_sig_dbm: Option<f32>,
    /// RX2 MaxBin source dBm.
    pub smeter_rx2_peakbin_dbm: Option<f32>,
    /// When this connection last got `rx_channel_sensors_ex`. While that is
    /// recent the plain `rx_channel_sensors` is ignored (its instant values
    /// would override the average); once it is not, the plain one counts
    /// again. Per connection and by time - until build 137 a process-wide
    /// flag, set once and never cleared: a Thetis with the extensions off,
    /// after one with them on, left the S-meter frozen.
    sensors_ex_at: Option<Instant>,
    pub rx2_nr_level: u8,
    pub rx2_anf_on: bool,
    pub rx2_agc_mode: u8,
    pub rx2_agc_gain: i16,
    pub rx2_sql_enable: bool,
    pub rx2_sql_level: u8,
    pub rx2_nb_level: u8,
    pub rx2_binaural: bool,
    pub rx2_apf_enable: bool,
    pub rx2_vfo_lock: bool,
    pub filter_rx2_low_hz: i32,
    pub filter_rx2_high_hz: i32,
    // Compat fields (kept for ptt.rs interface)
    pub filter_index: u8,
    pub filter_rx2_index: u8,
    pub fm_deviation: u8,
    // Thetis TX-EQ (ZZET) snapshot for WAV-playback bypass. During a WAV
    // playback to the main radio the client asks us to turn TX-EQ off; we
    // query the operator's real setting first so we can restore the exact
    // prior state afterwards (not just force it on).
    pub thetis_txeq: bool,
    txeq_bypass_saved: Option<bool>,
    txeq_bypass_pending: bool,
    txeq_bypass_active: bool,
    /// A bypass that ended while TCI was down: the state to restore at the
    /// next READY.
    txeq_restore_due: Option<bool>,
    /// READY on this connection sent `txeq_restore_due` and kept it for the
    /// answer to a question: with the connection
    /// gone that answer cannot come, so the state is not said again.
    txeq_restore_sent: bool,
    // TX Monitor (MON_ENABLE)
    pub mon_on: bool,
    // VFO Sync readback
    pub vfo_sync_on: bool,
    // New TCI controls (v2.10.3.13)
    pub agc_mode: u8,
    pub agc_gain: i16,
    pub rit_enable: bool,
    pub rit_offset: i32,
    pub xit_enable: bool,
    pub xit_offset: i32,
    pub sql_enable: bool,
    pub sql_level: u8,
    pub nb_enable: bool,
    pub nb_level: u8,  // 0=off, 1=NB1, 2=NB2
    pub agc_auto_rx1: bool,
    pub agc_auto_rx2: bool,
    /// Last diversity sweep result (forwarded to clients)
    pub diversity_sweep_result: Option<(String, Vec<(f32, f32)>)>,
    /// Auto-null progress: (round, total, phase, gain_db, smeter)
    pub diversity_auto_progress: Option<(u32, u32, f32, f32, f32)>,
    /// Auto-null done: (phase, gain_db, improvement_db)
    pub diversity_auto_done: Option<(f32, f32, f32)>,
    pub cw_keyer_speed: u8,
    pub vfo_lock: bool,
    pub binaural: bool,
    pub apf_enable: bool,
    // Mute, RX mute, notch filter, balance
    pub mute: bool,
    pub rx_mute: bool,
    pub nf_enable: bool,
    pub rx2_nf_enable: bool,
    pub rx_balance: i8,
    // Tune state (TCI: tune)
    /// TUNE on either receiver - RX1 or RX2/VFO-B TX. One flag, because every
    /// reader asks "is Thetis putting out a carrier", not "on which receiver"
    /// (build 62 kept only receiver 0).
    tune_active: bool,
    /// Since when a Tune is on that has not said a power yet. Not with a PTT of ours, whose power
    /// it would be, and not for one that went with the connection.
    tune_unsaid: Option<Instant>,
    /// The S readings of RX1 right after a transmission of ours.
    after_over: Option<AfterOver>,
    /// Per receiver, so a TUNE OFF on one does not clear a TUNE ON on the other:
    /// what Thetis reports.
    pub(crate) tune_rx: [bool; 2],
    /// Per receiver, what we sent (`tune_from_us`). Kept apart from what Thetis
    /// reports, so our own TUNE OFF does not end a TUNE Thetis still reports;
    /// a TUNE OFF Thetis reports ends ours too. Not the same as `we_tune`: this
    /// one is what is on the air from us and goes with the link
    /// (`handle_disconnect`); `we_tune` is what we want and outlives the link,
    /// for the safety at the reconnect.
    tune_ours: [bool; 2],
    // Tune drive level (TCI: tune_drive, 0-100)
    pub tune_drive: u8,
    // Monitor volume in dB (TCI: mon_volume, typically -40..0)
    pub mon_volume: i8,
    /// Meter calibration offset per receiver (dB, from calibration_ex field 1)
    /// For ANAN-7000DLE default is ~4.84 dB
    pub meter_cal_offset: [f32; 2],
    /// Transverter gain offset per receiver (dB, 0 when no xvtr)
    pub xvtr_gain_offset: [f32; 2],
    /// 6m LNA gain offset per receiver (dB, 0 unless on 6m)
    pub six_m_gain_offset: [f32; 2],
    /// Raw TCI peakBinDbm for auto-calibration of spectrum offset
    pub smeter_raw_dbm: [Option<f32>; 2],
    /// S9-frequency threshold in Hz. Above this VFO frequency the S-meter
    /// scale shifts to S9 = -93 dBm (IARU VHF/UHF). Updated dynamically from
    /// the fork-extension push `s9_frequency_ex`; default 50_000_000 Hz
    /// matches the IARU Region 1 convention so stock-Thetis / extensions-off
    /// renders correctly without the fork push.
    pub s9_frequency_hz: u64,
    // TX Profile names from tx_profiles_ex (ordered list)
    pub tx_profile_names: Vec<String>,
    // Current TX profile name from tx_profile_ex
    pub tx_profile_name: String,

    // --- Audio channels ---
    /// RX1 audio receiver: Vec<f32> chunks at 48kHz mono
    pub rx1_audio_rx: Option<mpsc::Receiver<Vec<f32>>>,
    /// RX2 audio receiver: Vec<f32> chunks at 48kHz mono
    pub rx2_audio_rx: Option<mpsc::Receiver<Vec<f32>>>,
    /// Binaural right channel audio: Vec<f32> chunks at 48kHz mono (channel 1 of stereo TCI audio)
    pub bin_r_audio_rx: Option<mpsc::Receiver<Vec<f32>>>,
    /// TX audio channel: sends audio to the reader task for low-latency TX_CHRONO response
    tx_audio_tx: Option<mpsc::Sender<Vec<f32>>>,
    /// What stands in the reader's TX ring, published by the ring itself
    /// (build 193); `None` while there is no reader.
    tx_ring_level: Option<Arc<AtomicUsize>>,
    /// The lead the reader's TX ring builds at the start of an over, in samples
    /// (`tx_lead_samples`); set when the radio software says who it is.
    /// `None` while there is no reader.
    tx_lead: Option<Arc<AtomicUsize>>,
    /// How many times this server sent Thetis TRX off (build 196): the reader
    /// drops the requests that wait when it changes, at once - Thetis's own
    /// `trx:..,false` comes only after its whole switch to RX, and an answer
    /// in between went into Thetis's next MOX (home test of build 195).
    tx_off_count: Arc<AtomicU64>,
    /// `tx_active` for the reader: a TX audio request is answered only while a
    /// ThetisLink client holds the PTT. hpsdr-rs asks also when it was keyed
    /// on its own, and in its Auto source an answer, even silence, wins over
    /// its own microphone.
    tx_keyed_here: Arc<AtomicBool>,
    /// TX audio chunks lost at a full channel to the reader (build 105).
    tx_audio_dropped: u64,
    /// Whether the last TX audio refusal was a gone reader: a change of
    /// reason is said whatever the count.
    tx_audio_last_gone: bool,
    /// Whether audio streams are active
    audio_started: bool,

    // --- IQ channels ---
    /// IQ RX1 receiver: Vec<(f32, f32)> I/Q pairs
    pub iq_rx1_rx: Option<crate::iq_queue::IqReceiver>,
    /// IQ RX2 receiver: Vec<(f32, f32)> I/Q pairs
    pub iq_rx2_rx: Option<crate::iq_queue::IqReceiver>,
    /// Whether IQ streams are active
    pub(crate) iq_started: bool,
    /// Requested IQ sample rate
    pub(crate) iq_sample_rate: u32,

    // --- Extended controls (TCI _ex commands) ---
    pub step_att_rx1: i32,
    pub step_att_rx2: i32,
    /// Stock v2.10.3.14: rx_step_att_enabled_ex per receiver
    pub step_att_enabled_rx1: bool,
    pub step_att_enabled_rx2: bool,
    /// Stock v2.10.3.14: rx_preamp_att_ex (signed; negative = preamp gain)
    pub preamp_att_rx1: i32,
    pub preamp_att_rx2: i32,
    /// Stock v2.10.3.14: tx_filter_band_ex (Hz)
    pub tx_filter_low_hz: i32,
    pub tx_filter_high_hz: i32,
    /// True as soon as Thetis has reported at least one tx_filter_band_ex ->
    /// TX-filter is adjustable (stock 2.10.3.14+ / fork). The client uses
    /// this (via the TxFilterBand push) to activate the TX-bandwidth UI.
    pub tx_filter_known: bool,
    pub diversity_enabled: bool,
    /// Last-known Thetis "Receive only" (RXOnly) state, tracked via the
    /// `rx_only_ex` echo. The TL-server snapshots this before taking over
    /// (RX-only Amplitec position) and restores it on release.
    pub rx_only: bool,
    pub diversity_ref: u8,
    pub diversity_source: u8,
    pub diversity_gain_rx1: u16,
    pub diversity_gain_rx2: u16,
    pub diversity_gain_multi: u16,  // multi × 100 (range 100..1000 = 1.00..10.00); TL2-1 fork-only
    pub diversity_phase: i32,

    // --- DDC sample rate ---
    pub ddc_sample_rate_rx1: u32,
    pub ddc_sample_rate_rx2: u32,
    pub ddc_sample_rates: Vec<u32>,

    // --- Server capabilities ---
    /// Feature flags received from Thetis via tci_caps_ex
    pub server_caps: HashSet<String>,
    /// What the radio software said about itself at connect (`app_ex`,
    /// `protocol`, `device`, ...); cleared with the connection.
    pub sdr_identity: crate::tci_parser::SdrIdentity,

    /// Last poll for filter preset index (ZZFI/ZZFJ via run_cat_ex)
    /// - stock v2.10.3.14 has no native push for filter preset index.
    last_filter_preset_poll: Instant,
    /// Last refresh of the DDC centre (`dds`). Thetis pushes that only on
    /// change, so a missed push leaves the stored centre wrong indefinitely.
    last_dds_poll: Instant,

    /// TL2-1 ctun-auto-recenter: per-RX trigger state-machines + flag-clear timers.
    /// Cap-gated via `auto_recenter_ex` (advertised by Thetis fork only when the
    /// extensions checkbox is on). Serialized via &mut self / single async task -
    /// no separate mutex needed.
    pub ctun_recenter: crate::ctun_recenter::CtunRecenterState,

    /// TL2-1 ctun-auto-recenter: track previous PTT state for off-edge detection
    /// (PTT-off forces eval). Mirror of self.tx_active.
    prev_tx_active_for_ctun: bool,

    /// TL2-1 ctun-auto-recenter: previous VFO per RX for band-switch heuristic
    /// (VFO-jump > DDC-bandwidth -> band-switch detected).
    prev_vfo_a_for_ctun: u64,
    prev_vfo_b_for_ctun: u64,

    /// TL2-1 ctun-auto-recenter: cached effective zoom (MIN-aggregation over all
    /// connected clients per RX). Network.rs updates these values on every
    /// client-zoom-change/connect/disconnect. tci.rs uses them in trigger-eval
    /// on vfo-events. None = no clients with spectrum_enabled for that RX.
    pub effective_zoom_rx1_cache: Option<f32>,
    pub effective_zoom_rx2_cache: Option<f32>,

    /// TL2-1 ctun-auto-recenter: Thetis-originated TX state from
    /// `TciNotification::Trx`. `self.tx_active` is set by PttController
    /// (TL-server PTT path). On Thetis-self, footswitch, etc. Thetis updates us via
    /// TRX-notif but PttController does not see that -> ctun trigger could start a
    /// recenter-burst during TX. This flag mirrors the TRX-event so the
    /// trigger-eval can choose `tx_active OR thetis_tx_active`.
    thetis_tx_active: bool,
    /// What the "TCI TRX" line last said (`TrxLine`), forgotten at a link-down.
    trx_line: TrxLine,
    /// The receiver of Thetis' last "transmitting" report, so the RX-only loop
    /// can stop a TX that was already on there (build 220).
    pub thetis_tx_receiver: u32,
    /// TCI connections made so far; a new one gets the DX spots again (build 220).
    connections: u64,
    /// Thetis answered a `run_cat_ex` in this connection (stock v2.10.3.14+, or
    /// the fork), so CAT `ZZTI1` reaches it (build 221).
    pub answers_run_cat_ex: bool,
    /// The first TRX report per receiver on this connection (build 213): one
    /// that says "transmitting" while this server does not transmit is a PTT
    /// left behind by a connection that went away (`FirstReport`).
    first_trx: FirstReport,
    /// The same for TUNE (build 214): a tune carrier left behind.
    first_tune: FirstReport,
    /// Per receiver: does this server want TUNE on (`TuneIntent`, builds
    /// 214-215)? Recorded in `send`, the one way every TUNE goes out, before the
    /// connection is checked - so like `tx_active` it is our intent, also while
    /// TCI is gone.
    we_tune: TuneIntent,
    /// Shared "current Amplitec-A position is RX-only" flag (clone of the
    /// flag in `PttController::tx_blocked`). Updated by the broadcast-loop in
    /// `network.rs`; used in `send`, which refuses every command that keys
    /// the transmitter (`keys_the_transmitter`), and in the TRX-notification
    /// handler to immediately stop Thetis-direct PTT (spacebar, hardware-PTT).
    /// Default: dummy Arc that is always `false`.
    tx_blocked: Arc<AtomicBool>,
    /// The Amplitec-A position is RX-only (or a switch to one waits), apart from
    /// why `tx_blocked` is shut: only this answers a TX keyed at the radio PC
    /// and refuses lifting the radio's own receive-only. After a safety loss
    /// the gate stays shut for our own paths, and the operator at the radio
    /// keeps transmitting on an antenna that may.
    rx_only_position: Arc<AtomicBool>,
    /// Per receiver, the TRX Thetis reports; `thetis_tx_active` is either.
    thetis_trx_rx: [bool; 2],
}

/// Parsed TCI notifications from the reader task
// TciNotification enum defined in tci_parser.rs (imported via `use crate::tci_parser::*`)

/// The S readings of RX1 in the second after a transmission, with when each came: how soon the
/// receiver is back, and what its meter says until then.
#[derive(Debug)]
struct AfterOver {
    ended: Instant,
    readings: String,
}

impl AfterOver {
    const LASTS: std::time::Duration = std::time::Duration::from_secs(1);

    fn new(ended: Instant) -> Self {
        Self { ended, readings: String::new() }
    }

    /// A reading; the line for the log with the first one after that second.
    fn take(&mut self, dbm: f32, sig: Option<f32>, now: Instant) -> Option<String> {
        let after = now.saturating_duration_since(self.ended);
        let sig = sig.map(|s| format!("/{s:.1}")).unwrap_or_default();
        self.readings.push_str(&format!(" {}={dbm:.1}{sig}", after.as_millis()));
        (after >= Self::LASTS).then(|| self.line())
    }

    /// The line for the log, with the readings there were.
    fn line(&self) -> String {
        let readings = if self.readings.is_empty() { " none" } else { &self.readings };
        format!("TCI: S readings of RX1 after the end of the transmission, ms=dBm (average/signal):{readings}")
    }
}

/// How long the `_ex` sensor format counts as current after its last message.
/// Thetis sends it several times a second; two seconds without one means it
/// stopped.
pub(crate) const SENSORS_EX_FRESH: std::time::Duration = std::time::Duration::from_secs(2);

pub(crate) fn sensors_ex_fresh(at: Option<Instant>, now: Instant) -> bool {
    at.map_or(false, |t| now.saturating_duration_since(t) < SENSORS_EX_FRESH)
}

/// What a sensor message does - the four ways, in one place (the
/// decision the S-meter fault came from, which used to be inline).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SensorUse {
    /// An `_ex` message: cached; `newly` when the format was not current.
    Extended { newly: bool },
    /// A plain message while `_ex` is current: ignored.
    IgnorePlain,
    /// A plain message, `_ex` having stopped: its cached values are forgotten
    /// (once - the stamp is cleared with them) and the plain one counts.
    PlainAfterExtendedStopped,
    /// A plain message, no `_ex` ever on this connection.
    Plain,
}

pub(crate) fn sensor_use(is_ex: bool, ex_at: Option<Instant>, now: Instant) -> SensorUse {
    let fresh = sensors_ex_fresh(ex_at, now);
    if is_ex {
        SensorUse::Extended { newly: !fresh }
    } else if fresh {
        SensorUse::IgnorePlain
    } else if ex_at.is_some() {
        SensorUse::PlainAfterExtendedStopped
    } else {
        SensorUse::Plain
    }
}

/// What the end of a WAV-playback TX-EQ bypass sends: only the undo of this
/// server's own `ZZET0`, which went out once `ZZET` answered with the prior
/// state.
fn txeq_bypass_restore(saved: Option<bool>) -> Option<&'static str> {
    saved.map(|on| if on { "ZZET1" } else { "ZZET0" })
}

/// How long the mode asked of Thetis counts for a filter check: Thetis reports a
/// mode change ~0.1 s after it is asked (field log 2026-10-17), and a band
/// change sends the mode and the filter right after each other (build 244).
pub const ASKED_MODE_HOLD: std::time::Duration = std::time::Duration::from_secs(2);

/// The mode a filter is checked against: the one just asked of Thetis while it is
/// fresh, else the one Thetis reports (build 244).
pub fn mode_for_filter(asked: Option<(u8, Instant)>, reported: u8, now: Instant) -> u8 {
    match asked {
        Some((mode, at)) if now.duration_since(at) < ASKED_MODE_HOLD => mode,
        _ => reported,
    }
}

/// How long a receiver's volume must stand still before its line is logged: a
/// drag on a slider sends a value per step, the line is about where it ended.
pub const VOLUME_SETTLE: std::time::Duration = std::time::Duration::from_secs(1);

/// A receiver's volume as the dB TCI carries, on Thetis's own scale: the
/// percent is Thetis's 0..100 setting, a linear gain, sent as 20*log10 of it,
/// and 0 is -60 dB (`dbToAudioGain`/`audioGainToDb` in Thetis's TCIServer.cs).
///
/// A quarter step above the percent: Thetis keeps the integer part of the gain
/// it computes, and a value exactly on the step can land a hair under it and
/// lose one. A quarter step stays inside the step there, and an SDR that keeps
/// the gain as it is reports back a value that rounds to the same percent.
pub(crate) fn volume_to_db(pct: u8) -> f32 {
    match pct {
        0 => -60.0,
        p if p >= 100 => 0.0,
        p => 20.0 * ((p as f32 + 0.25) / 100.0).log10(),
    }
}

/// The percent for a volume TCI reports, the way back of [`volume_to_db`]:
/// -60 dB and below is 0 (an SDR may say -100 for silence), rounded rather
/// than cut, so a report two decimals wide gives the step it came from.
pub(crate) fn volume_from_db(db: f32) -> u8 {
    if !(db > -60.0) {
        return 0;
    }
    (10f32.powf(db / 20.0) * 100.0).round().clamp(0.0, 100.0) as u8
}

/// A receiver's squelch level as the dB TCI carries (-140..0) from the
/// clients' slider (0..=`SQL_LEVEL_MAX`; above it is 0 dB). One place for RX1 and RX2:
/// until 2.14.2-dev build 4 only RX1 converted, and RX2 sent the slider as dB
/// (`sql_level:1,80`), a threshold no signal reaches, so RX2 fell silent as
/// soon as its squelch was on.
pub(crate) fn sql_level_to_db(level: u16) -> i16 {
    let max = sdr_remote_core::SQL_LEVEL_MAX;
    level.min(max) as i16 - max as i16
}

/// The slider position for a squelch level TCI reports, the way back of
/// [`sql_level_to_db`]. Until build 4 a report was read as an unsigned number,
/// so every real one (negative) was dropped, and a level the server set itself
/// was kept as its dB wrapped into a byte (-98 as 158).
pub(crate) fn sql_level_from_db(db: i16) -> u8 {
    let max = sdr_remote_core::SQL_LEVEL_MAX as i16;
    (db.clamp(-max, 0) + max) as u8
}

/// The AGC gain as the server sets and keeps it: in `AGC_GAIN_DB`, whatever a
/// client or a report says. One place for both receivers.
pub(crate) fn agc_gain_in_range(db: i16) -> i16 {
    db.clamp(*sdr_remote_core::AGC_GAIN_DB.start(), *sdr_remote_core::AGC_GAIN_DB.end())
}

#[cfg(test)]
mod agc_gain_tests {
    use super::agc_gain_in_range;
    use crate::tci_parser::{parse_tci_text, TciNotification};

    /// A gain below 0 dB is read with its sign (until build 5 the report was
    /// dropped), and the server keeps every gain in `AGC_GAIN_DB`.
    #[test]
    fn the_agc_gain_is_read_with_its_sign_and_kept_in_range() {
        for (line, want) in [("agc_gain:0,-10", (0, -10)), ("agc_gain:1,95", (1, 95)), ("agc_gain:0,-20.0", (0, -20))] {
            match parse_tci_text(line) {
                Some(TciNotification::AgcGain { receiver, gain }) => assert_eq!((receiver, gain), want, "{line}"),
                _ => panic!("{line}: not read as an AGC gain"),
            }
        }
        assert_eq!(agc_gain_in_range(-50), -20);
        assert_eq!(agc_gain_in_range(200), 120);
        assert_eq!(agc_gain_in_range(80), 80);
        assert_eq!(sdr_remote_core::AGC_GAIN_DB, -20..=120, "Thetis's own range");
        let net = &sdr_remote_core::source_text::production_code(include_str!("network.rs"));
        assert_eq!(net.matches("ptt.set_agc_gain(ctrl.value as i16).await;").count(), 1);
        assert_eq!(net.matches("ptt.set_rx2_agc_gain(ctrl.value as i16).await;").count(), 1);
        assert!(!net.contains("min(120) as u8"));
        // The way back: the server's push keeps the sign in the u16's bits, the
        // engine reads it back as i16 (`sdr-remote-logic`, `buffer_view.rs`).
        assert_eq!(net.matches("(ControlId::AgcGain, agc_gain as u16),").count(), 1);
        assert_eq!(net.matches("(ControlId::Rx2AgcGain, rx2_agc_gain as u16),").count(), 1);
        assert_eq!(((-10i16) as u16) as i16, -10, "the sign survives the round trip");
    }
}

#[cfg(test)]
mod sql_level_tests {
    use super::{sql_level_from_db, sql_level_to_db};

    /// Every slider step goes there and back as itself, for both receivers
    /// (one function), and a report from the radio software reads back to its
    /// step.
    #[test]
    fn every_squelch_step_goes_there_and_back_as_itself() {
        for level in 0..=140u16 {
            let db = sql_level_to_db(level);
            assert!((-140..=0).contains(&db), "{level}: {db}");
            assert_eq!(sql_level_from_db(db), level as u8, "{level}");
        }
        for level in 141..=200u16 {
            assert_eq!(sql_level_to_db(level), 0, "{level}: the top is 0 dB");
        }
        assert_eq!(sql_level_to_db(0), -140, "open");
        assert_eq!(sql_level_to_db(42), -98, "hpsdr-rs's own level at connect");
        assert_eq!(sql_level_from_db(-98), 42);
        assert_eq!(sql_level_from_db(-200), 0);
        assert_eq!(sql_level_from_db(10), 140);
        assert_eq!(sdr_remote_core::SQL_LEVEL_MAX, 140, "the top of the slider is 0 dB");

        // A report is read with its sign (hpsdr-rs at connect, Thetis).
        use crate::tci_parser::{parse_tci_text, TciNotification};
        for (line, want) in [("sql_level:0,-98", (0, -98)), ("sql_level:1,0", (1, 0)), ("sql_level:1,-60.4", (1, -60))] {
            match parse_tci_text(line) {
                Some(TciNotification::SqlLevel { receiver, level }) => assert_eq!((receiver, level), want, "{line}"),
                _ => panic!("{line}: not read as a squelch level"),
            }
        }

        // Both receivers convert, there and back; the old ways are gone.
        let cmds = include_str!("tci_commands.rs");
        assert_eq!(cmds.matches("let db = sql_level_to_db(level);").count(), 2, "RX1 and RX2");
        assert_eq!(cmds.matches("sql_level_from_db(db);").count(), 2);
        let net = include_str!("network.rs");
        assert_eq!(net.matches("ptt.set_sql_level(ctrl.value).await;").count(), 1);
        assert_eq!(net.matches("ptt.set_rx2_sql_level(ctrl.value).await;").count(), 1);
        assert!(!net.contains("(ctrl.value as i16) - 140"));
        let src = include_str!("tci.rs");
        let me = src.find("mod sql_level_tests").unwrap();
        let tci = format!("{}{}", &src[..me], &src[me + src[me..].find("\n}\n").unwrap()..]);
        assert_eq!(tci.matches("TciNotification::SqlLevel { receiver: 0, level } => { self.sql_level = sql_level_from_db(level); }").count(), 1);
        assert_eq!(tci.matches("TciNotification::SqlLevel { receiver: 1, level } => { self.rx2_sql_level = sql_level_from_db(level); }").count(), 1);
    }
}

/// What one receiver's volume did since its last line: the value a client
/// asked for and the value Thetis reported. One line once neither changed for
/// `VOLUME_SETTLE`; the value Thetis reports at connect gives the first.
#[derive(Debug, Default)]
pub(crate) struct VolumeTrail {
    asked: Option<(u8, String)>,
    reported: Option<(f32, u8)>,
    changed: Option<Instant>,
}

impl VolumeTrail {
    pub(crate) fn asked(&mut self, pct: u8, who: String, now: Instant) {
        self.asked = Some((pct, who));
        self.changed = Some(now);
    }

    pub(crate) fn reported(&mut self, db: f32, pct: u8, now: Instant) {
        self.reported = Some((db, pct));
        self.changed = Some(now);
    }

    /// The line, once per change, after it stood still for `VOLUME_SETTLE`.
    pub(crate) fn settled(&mut self, now: Instant) -> Option<String> {
        let changed = self.changed?;
        if now.duration_since(changed) < VOLUME_SETTLE {
            return None;
        }
        self.changed = None;
        let thetis = match self.reported {
            Some((db, pct)) => format!("Thetis reports {:.1} dB ({} %)", db, pct),
            None => "Thetis has reported nothing yet".to_string(),
        };
        Some(match self.asked.take() {
            Some((pct, who)) => format!("{} % asked by {}; {}", pct, who, thetis),
            None => thetis,
        })
    }
}

#[cfg(test)]
mod volume_trail_tests {
    use super::*;

    /// Every percent reaches Thetis as itself and comes back as itself, on
    /// Thetis's own arithmetic (the integer part of the gain, and its report
    /// two decimals wide), and on an SDR that keeps the gain as it is.
    #[test]
    fn every_volume_step_goes_there_and_back_as_itself() {
        let wire = |pct: u8| -> f64 { format!("{:.3}", volume_to_db(pct)).parse().unwrap() };
        // TCIServer.cs: dbToAudioGain, the (int) of it, and audioGainToDb.
        let thetis_takes = |db: f64| -> i32 {
            let gain = if db <= -60.0 { 0.0 } else if db >= 0.0 { 1.0 } else { 10f64.powf(db / 20.0) };
            (gain * 100.0) as i32
        };
        let thetis_says = |n: i32| -> f32 {
            let gain = n as f64 / 100.0;
            let db = if gain <= 0.0 { -60.0 } else if gain >= 1.0 { 0.0 } else { 20.0 * gain.log10() };
            format!("{:.2}", db).parse().unwrap()
        };
        let keeps_gain_says = |db: f64| -> f32 {
            let gain = 10f64.powf(db / 20.0);
            let db = if gain <= 0.0001 { -100.0 } else { 20.0 * gain.log10() };
            format!("{:.2}", db).parse().unwrap()
        };
        for pass in 0..2 {
            for pct in 0..=100u8 {
                let n = thetis_takes(wire(pct));
                assert_eq!(n, pct as i32, "pass {pass}: {pct} % is Thetis's {pct}");
                assert_eq!(volume_from_db(thetis_says(n)), pct, "pass {pass}: and Thetis's {pct} is {pct} %");
                assert_eq!(volume_from_db(keeps_gain_says(wire(pct))), pct, "pass {pass}: {pct} % kept as a gain");
            }
        }
        assert_eq!(volume_from_db(-100.0), 0, "silence said deeper than -60");
        assert_eq!(volume_from_db(f32::NAN), 0);
        assert_eq!(volume_from_db(3.0), 100, "above unity is the top");
        assert_eq!(volume_to_db(200), 0.0);
        assert_eq!(volume_to_db(0), -60.0, "0 % is the floor Thetis and an SDR read as off");
    }

    /// A volume Thetis reports lands on its own receiver, on Thetis's scale,
    /// with its line; the sub receiver's slider (channel 1) is not RX1's.
    /// Twice, on the same connection.
    #[test]
    fn a_reported_volume_lands_on_its_own_receiver() {
        use crate::tci_parser::TciNotification;
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let mut t = TciConnection::new(None);
        let later = || Instant::now() + VOLUME_SETTLE * 2;
        for pass in 0..2 {
            rt.block_on(t.handle_notification(TciNotification::RxVolume { receiver: 0, _sub_rx: 0, db: -6.02 }));
            rt.block_on(t.handle_notification(TciNotification::RxVolume { receiver: 1, _sub_rx: 0, db: -3.10 }));
            assert_eq!((t.rx_af_gain, t.rx2_af_gain), (50, 70), "pass {pass}: Thetis's 50 and 70, each on its own");
            assert_eq!(t.volume_trail[0].settled(later()).as_deref(), Some("Thetis reports -6.0 dB (50 %)"), "pass {pass}");
            assert_eq!(t.volume_trail[1].settled(later()).as_deref(), Some("Thetis reports -3.1 dB (70 %)"), "pass {pass}");
            rt.block_on(t.handle_notification(TciNotification::RxVolume { receiver: 0, _sub_rx: 1, db: 0.0 }));
            rt.block_on(t.handle_notification(TciNotification::RxVolume { receiver: 0, _sub_rx: 1, db: -60.0 }));
            assert_eq!(t.rx_af_gain, 50, "pass {pass}: the sub receiver's slider is not RX1's");
            assert_eq!(t.volume_trail[0].settled(later()), None, "pass {pass}: nor its line");
            t.handle_disconnect();
        }
    }

    /// One line per change, once it stands still: a drag is one line, the
    /// second drag another, and a value set at the radio says so.
    #[test]
    fn a_volume_is_logged_once_it_stands_still() {
        let t0 = Instant::now();
        let ms = |n: u64| t0 + std::time::Duration::from_millis(n);
        let mut trail = VolumeTrail::default();
        assert_eq!(trail.settled(ms(5_000)), None, "nothing happened");
        for pass in 0..2u64 {
            let at = pass * 10_000;
            for step in 0..5u64 {
                trail.asked(50 + step as u8, "client".into(), ms(at + step * 100));
                trail.reported(-30.0 + step as f32, 50 + step as u8, ms(at + step * 100 + 50));
            }
            assert_eq!(trail.settled(ms(at + 900)), None, "pass {pass}: still moving");
            assert_eq!(
                trail.settled(ms(at + 1_450)).as_deref(),
                Some("54 % asked by client; Thetis reports -26.0 dB (54 %)"),
                "pass {pass}: where the drag ended"
            );
            assert_eq!(trail.settled(ms(at + 5_000)), None, "pass {pass}: once");
        }
        trail.reported(-12.0, 80, ms(30_000));
        assert_eq!(trail.settled(ms(31_000)).as_deref(), Some("Thetis reports -12.0 dB (80 %)"), "set at the radio");
        let mut asked_only = VolumeTrail::default();
        asked_only.asked(40, "client".into(), ms(0));
        assert_eq!(asked_only.settled(ms(1_000)).as_deref(), Some("40 % asked by client; Thetis has reported nothing yet"));
    }

    /// Both receivers' volume go through one setter, which notes who asked,
    /// and the poll logs what stood still.
    #[test]
    fn both_receivers_volume_goes_through_the_one_setter() {
        let code = |s: &str| sdr_remote_core::source_text::production_code(s).to_string();
        let net = code(include_str!("network.rs"));
        assert_eq!(net.matches("ptt.set_rx_af_gain(0, val as u8, addr.to_string()).await;").count(), 1);
        assert_eq!(net.matches("ptt.set_rx_af_gain(1, val as u8, addr.to_string()).await;").count(), 1);
        let ptt = code(include_str!("ptt.rs"));
        assert_eq!(ptt.matches("self.tci.set_rx_af_gain(receiver, level, who).await").count(), 1, "the receiver survives the pass-through");
        assert!(!net.contains("rx_volume:"), "no volume sent around the setter");
        let cmds = code(include_str!("tci_commands.rs"));
        assert_eq!(cmds.matches("rx_volume:").count(), 1);
        assert_eq!(cmds.matches("trail.asked(level, who, Instant::now());").count(), 1);
        let tci = code(include_str!("tci.rs"));
        assert_eq!(tci.matches("trail.reported(db, pct, Instant::now());").count(), 1);
        assert_eq!(tci.matches("if let Some(line) = trail.settled(now) {").count(), 1);
        // The setter's own body: the receiver reaches the wire and its own
        // trail, on the one scale, and only what went out counts as asked.
        let setter = &cmds[cmds.find("pub async fn set_rx_af_gain(").unwrap()..];
        let setter = &setter[..setter.find("\n    pub ").unwrap()];
        assert_eq!(setter.matches("let cmd = format!(\"rx_volume:{},0,{:.3};\", receiver, db);").count(), 1, "the receiver reaches the wire");
        assert_eq!(setter.matches("self.send(&cmd).await;").count(), 1, "and it is sent");
        assert_eq!(setter.matches("let db = crate::tci::volume_to_db(level);").count(), 1, "on Thetis's scale");
        assert_eq!(tci.matches("let pct = volume_from_db(db);").count(), 1, "and back on the same one");
        assert_eq!(setter.matches("self.volume_trail.get_mut(receiver as usize)").count(), 1, "the asker's own trail");
        assert!(setter.find("self.send(&cmd).await;").unwrap() < setter.find("let sent = self.is_connected();").unwrap(),
            "connected is read after send: a send that failed is not asked");
        assert!(setter.find("if sent {").unwrap() < setter.find("trail.asked(").unwrap(), "asked only once sent");
        assert_eq!(tci.matches("self.volume_trail.get_mut(receiver as usize)").count(), 1, "the report's own trail");
        assert_eq!(tci.matches("pub(crate) volume_trail: [VolumeTrail; 2],").count(), 1, "one per receiver");
        assert_eq!(tci.matches("for (rx, trail) in self.volume_trail.iter_mut().enumerate() {").count(), 1, "both of them");
        assert_eq!(tci.matches("info!(\"RX{} volume: {}\", rx + 1, line);").count(), 1, "the line it logs");
        // Both receivers asked at connect, and the trail goes with its Thetis.
        assert_eq!(tci.matches("self.send(\"rx_volume:0,0;\").await;").count(), 1);
        assert_eq!(tci.matches("        self.send(\"rx_anf_enable:0;\").await;
        self.send(\"rx_volume:0,0;\").await;
        tokio::time::sleep(delay).await;
").count(),
            1, "asked plainly in the RX1 batch, nothing around it");
        assert_eq!(tci.matches("self.send(\"rx_volume:1,0;\").await;").count(), 1);
        assert_eq!(tci.matches("        self.send(\"rx_nf_enable:1;\").await;\n        self.send(\"rx_volume:1,0;\").await;\n        tokio::time::sleep(delay).await;\n").count(),
            1, "asked plainly in the RX2 batch, nothing around it");
        let gone = &tci[tci.find("fn handle_disconnect(&mut self) {").unwrap()..];
        let gone = &gone[..gone.find("\n    }\n").unwrap()];
        assert_eq!(gone.matches("self.volume_trail = Default::default();").count(), 1, "cleared with the connection");
        // And again when the next one comes: a report that came in between is
        // not this one's. The channel and the flag are set, and cleared, as a pair.
        let came = &tci[tci.find("pub fn accept_stream(").unwrap()..];
        let came = &came[..came.find("
    }
").unwrap()];
        assert_eq!(came.matches("self.volume_trail = Default::default();").count(), 1, "cleared for the next one");
        assert_eq!(came.matches("self.cmd_tx = Some(cmd_tx);").count(), 1);
        assert_eq!(came.matches("self.connected = true;").count(), 1);
        assert_eq!(gone.matches("        self.connected = false;
        self.cmd_tx = None;
").count(), 1, "gone together");
    }

    /// The TX profiles are the program's on this connection: a link that
    /// drops takes the list, the name and the number with it, so the next
    /// radio software (or none) never inherits them.
    #[test]
    fn the_tx_profiles_go_with_the_connection() {
        let mut t = TciConnection::new(None);
        for pass in 0..2 {
            t.tx_profile_names = vec!["nieuw1".into(), "rode usb".into()];
            t.tx_profile_name = "rode usb".into();
            t.tx_profile = 1;
            t.disconnect_for_test();
            assert!(t.tx_profile_names.is_empty(), "pass {pass}: the list");
            assert!(t.tx_profile_name.is_empty(), "pass {pass}: the name");
            assert_eq!(t.tx_profile, 0, "pass {pass}: the number");
        }
    }

    /// What counts as asked, on the connection itself: only a volume that was
    /// handed on to Thetis, a line left waiting goes with its connection, and
    /// the poll says what stood still. Twice, on the same connection.
    #[test]
    fn only_a_volume_handed_to_thetis_counts_as_asked() {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let mut t = TciConnection::new(None);
        let later = || Instant::now() + VOLUME_SETTLE * 2;
        for pass in 0..2 {
            // TCI down: nothing goes out, nothing is asked.
            t.connected = false;
            t.cmd_tx = None;
            rt.block_on(t.set_rx_af_gain(0, 40, "client".into()));
            assert_eq!(t.volume_trail[0].settled(later()), None, "pass {pass}: down");

            // Connected with an open channel: it goes out and counts.
            let (tx, mut rx) = mpsc::channel::<String>(16);
            t.connected = true;
            t.cmd_tx = Some(tx);
            rt.block_on(t.set_rx_af_gain(0, 46, "client".into()));
            assert_eq!(rx.try_recv().ok().as_deref(), Some("rx_volume:0,0,-6.698;"), "pass {pass}");
            assert_eq!(t.volume_trail[0].settled(later()).as_deref(),
                Some("46 % asked by client; Thetis has reported nothing yet"), "pass {pass}: open");
            // And RX2, on its own trail.
            rt.block_on(t.set_rx_af_gain(1, 70, "client".into()));
            assert_eq!(rx.try_recv().ok().as_deref(), Some("rx_volume:1,0,-3.067;"), "pass {pass}");
            assert_eq!(t.volume_trail[1].settled(later()).as_deref(),
                Some("70 % asked by client; Thetis has reported nothing yet"), "pass {pass}: RX2 open");
            assert_eq!(t.volume_trail[0].settled(later()), None, "pass {pass}: RX1 untouched");

            // A line still waiting when a send fails goes with the connection
            // that send ended.
            rt.block_on(t.set_rx_af_gain(0, 55, "client".into()));
            drop(rx);
            rt.block_on(t.set_rx_af_gain(1, 20, "client".into()));
            assert!(!t.is_connected(), "pass {pass}: the failed send disconnected");
            assert_eq!(t.volume_trail[0].settled(later()), None, "pass {pass}: the waiting line went too");

            // The writer is gone while `connected` still says yes: the send
            // ends the connection, and nothing counts as asked.
            let (tx, rx) = mpsc::channel::<String>(16);
            drop(rx);
            t.connected = true;
            t.cmd_tx = Some(tx);
            rt.block_on(t.set_rx_af_gain(0, 60, "client".into()));
            assert!(!t.is_connected(), "pass {pass}: the failed send disconnected");
            assert_eq!(t.volume_trail[0].settled(later()), None, "pass {pass}: writer gone");

            // The channel full: the same.
            let (tx, _rx) = mpsc::channel::<String>(1);
            tx.try_send("filler".into()).unwrap();
            t.connected = true;
            t.cmd_tx = Some(tx);
            rt.block_on(t.set_rx_af_gain(1, 70, "client".into()));
            assert!(!t.is_connected(), "pass {pass}: full");
            assert_eq!(t.volume_trail[1].settled(later()), None, "pass {pass}: channel full");

            // A line still waiting when Thetis goes is not the next one's.
            let (tx, _rx) = mpsc::channel::<String>(16);
            t.connected = true;
            t.cmd_tx = Some(tx);
            rt.block_on(t.set_rx_af_gain(0, 50, "client".into()));
            // What Thetis said goes too: the next pass opens on "nothing yet".
            t.volume_trail[0].reported(-6.0, 50, Instant::now());
            t.volume_trail[1].reported(-3.0, 70, Instant::now());
            t.handle_disconnect();
            assert_eq!(t.volume_trail[0].settled(later()), None, "pass {pass}: gone with its Thetis");
            assert_eq!(t.volume_trail[1].settled(later()), None, "pass {pass}: RX2's too");

            // The poll says a line that stood still, and then it is said.
            let (tx, _rx) = mpsc::channel::<String>(16);
            t.connected = true;
            t.cmd_tx = Some(tx);
            t.volume_trail[1].asked(30, "client".into(), Instant::now() - VOLUME_SETTLE * 2);
            rt.block_on(t.poll_and_parse());
            assert_eq!(t.volume_trail[1].settled(later()), None, "pass {pass}: the poll said it");
            t.handle_disconnect();
        }
    }
}

#[cfg(test)]
mod filter_mode_tests {
    use super::{mode_for_filter, ASKED_MODE_HOLD};
    use std::time::{Duration, Instant};

    /// A filter is checked against the mode just asked of Thetis while it is fresh,
    /// else against the one Thetis reports; both filter arms do so, and send only
    /// what fits (build 244).
    #[test]
    fn a_filter_goes_to_thetis_only_if_it_fits_the_mode() {
        let now = Instant::now();
        assert_eq!(mode_for_filter(None, 1, now), 1, "nothing asked: the reported mode");
        assert_eq!(mode_for_filter(Some((0, now)), 1, now), 0, "just asked: before Thetis confirms it");
        let old = now - ASKED_MODE_HOLD - Duration::from_millis(1);
        assert_eq!(mode_for_filter(Some((0, old)), 1, now), 1, "asked long ago: the reported mode");

        let src = include_str!("network.rs");
        let body = &sdr_remote_core::source_text::production_code(src);
        for (asked, reported, set, line) in [
            ("ptt.tci.asked_mode_a", "ptt.vfo_a_mode()", "ptt.set_filter(low, high).await;",
             "info!(\"Client {} filter: {} .. {} Hz does not fit mode {}: not sent to Thetis\""),
            ("ptt.tci.asked_mode_b", "ptt.vfo_b_mode()", "ptt.set_rx2_filter(low, high).await;",
             "info!(\"Client {} RX2 filter: {} .. {} Hz does not fit mode {}: not sent to Thetis\""),
        ] {
            let check = format!("let mode = crate::tci::mode_for_filter({asked}, {reported}, Instant::now());\n                                    if sdr_remote_core::filter_fit::edges_fit_mode(mode, low, high) {{");
            assert_eq!(body.matches(check.as_str()).count(), 1, "{set}");
            assert_eq!(body.matches(set).count(), 1, "{set}: only behind the check");
            let c = body.find(check.as_str()).unwrap();
            assert!(body[c..].find(set).unwrap() < body[c..].find(line).unwrap(), "{set}: sent when it fits");
        }
        let cmds = include_str!("tci_commands.rs");
        assert_eq!(cmds.matches("self.asked_mode_a = Some((mode, Instant::now()));").count(), 1);
        assert_eq!(cmds.matches("self.asked_mode_b = Some((mode, Instant::now()));").count(), 1);
    }
}

#[cfg(test)]
mod sdr_identity_tests {
    use super::*;
    use crate::tci_parser::IdentityLine;

    fn vfo_lines(rx: &mut mpsc::Receiver<String>) -> Vec<String> {
        let mut v = Vec::new();
        while let Ok(c) = rx.try_recv() {
            if c.to_ascii_uppercase().starts_with("VFO:") {
                v.push(c);
            }
        }
        v
    }

    fn hpsdr_rs() -> TciNotification {
        TciNotification::Identity(IdentityLine::App { name: "hpsdr-rs".into(), version: "0.15.2".into() })
    }

    fn vfo(receiver: u32, channel: u32, freq: u64) -> TciNotification {
        TciNotification::Vfo { receiver, channel, freq }
    }

    /// NR and NB keep the step the radio software said, in the order of Thetis (the message
    /// without the step first) and in that of hpsdr-rs (last), one after the other, twice.
    #[test]
    fn the_nr_and_nb_step_stays_when_a_message_says_only_on() {
        let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
        let mut t = TciConnection::new(None);
        for plain_last in [false, true, false, true] {
            let mut say = |line: &str| {
                let said = crate::tci_parser::parse_tci_text(line.trim_end_matches(';')).unwrap_or_else(|| panic!("{line}"));
                rt.block_on(t.handle_notification(said));
                (t.nr_level, t.rx2_nr_level, t.nb_level, t.rx2_nb_level)
            };
            for (what, rx, last) in [("nr", 0, 4u8), ("nr", 1, 4), ("nb", 0, 2), ("nb", 1, 2)] {
                let of = |all: (u8, u8, u8, u8)| match (what, rx) { ("nr", 0) => all.0, ("nr", _) => all.1, (_, 0) => all.2, _ => all.3 };
                for step in (1..=last).chain([last - 1, 0, last, 0]) {
                    let ex = format!("rx_{what}_enable_ex:{rx},{},{step};", step > 0);
                    let plain = format!("rx_{what}_enable:{rx},{};", step > 0);
                    let lines = if plain_last { [ex, plain] } else { [plain, ex] };
                    let all = lines.clone().map(|l| say(&l));
                    assert_eq!(of(all[1]), step, "{lines:?}");
                }
                // Only the one without a step, from off: on, at the first.
                assert_eq!(of(say(&format!("rx_{what}_enable:{rx},true;"))), 1);
                // Off with the step it had.
                assert_eq!(of(say(&format!("rx_{what}_enable_ex:{rx},false,2;"))), 0);
            }
        }
    }

    /// The highest power of the last second is what the clients get, read between two of their
    /// updates or not: one that went off the second leaves the next highest in it, also without a
    /// new reading. After it the last one said stays. Twice.
    #[test]
    fn the_forward_power_is_the_highest_of_the_last_second() {
        let start = Instant::now();
        let mut p = PowerHold::default();
        for pass in 0..2u64 {
            let at = |ms: u64| start + std::time::Duration::from_millis(pass * 10_000 + ms);
            for (ms, watts, shown) in [(0, 80.0, 80.0), (50, 20.0, 80.0), (100, 95.5, 95.5), (900, 60.0, 95.5), (1_050, 10.0, 95.5), (1_101, 12.0, 60.0)] {
                p.take(watts, at(ms));
                assert_eq!(p.watts(at(ms)), shown, "pass {pass}, {ms} ms");
            }
            for (ms, shown) in [(1_900, 60.0), (1_901, 12.0), (5_000, 12.0)] {
                assert_eq!(p.watts(at(ms)), shown, "pass {pass}, {ms} ms: nothing new said");
            }
            assert!(p.readings.len() <= 3);
            p = PowerHold::default();
            assert_eq!(p.watts(at(5_001)), 0.0);
        }
    }

    /// What the S-meter of RX1 says after a transmission goes to the log as one line, with the first
    /// reading after a second: not RX2, and not a reading that is not used. Followed by another or
    /// by the end of the connection before that one, with what there was. What is read here is what
    /// the log gets. Twice.
    #[test]
    fn the_s_readings_after_an_over_are_one_line() {
        use std::time::Duration;
        use std::cell::RefCell;
        thread_local! {
            static SAID: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
        }
        struct Keep;
        impl log::Log for Keep {
            fn enabled(&self, _: &log::Metadata) -> bool {
                true
            }
            // Per thread: another test that logs does not get into this one's reading.
            fn log(&self, r: &log::Record) {
                SAID.with(|v| v.borrow_mut().push(r.args().to_string()));
            }
            fn flush(&self) {}
        }
        log::set_boxed_logger(Box::new(Keep)).expect("the only logger in these tests");
        log::set_max_level(log::LevelFilter::Info);
        // Each line without its times, which are those of the test.
        let said = || -> Vec<usize> {
            let lines: Vec<String> = SAID.with(|v| v.borrow_mut().drain(..).filter(|l| l.contains("S readings of RX1")).collect());
            lines.iter().map(|l| {
                let n = l.matches("=-80.0").count();
                assert_eq!(n == 0, l.ends_with("(average/signal): none"), "a line without a reading says so: {l}");
                n
            }).collect()
        };
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let mut a = AfterOver::new(start);
        assert_eq!(a.take(-73.0, None, at(40)), None);
        assert_eq!(a.take(-138.2, Some(-400.0), at(999)), None);
        assert_eq!(a.take(-74.0, Some(-74.5), at(1000)).as_deref(), Some("TCI: S readings of RX1 after the end of the transmission, ms=dBm (average/signal): 40=-73.0 999=-138.2/-400.0 1000=-74.0/-74.5"));

        let rt = tokio::runtime::Builder::new_current_thread().enable_time().build().unwrap();
        let mut t = TciConnection::new(None);
        let reading = |t: &mut TciConnection, receiver: u32| {
            rt.block_on(t.handle_notification(TciNotification::RxChannelSensors { receiver, channel: 0, dbm: -80.0, dbm_sig: None, dbm_peakbin: None }))
        };
        let noted = |t: &TciConnection| t.after_over.as_ref().map(|a| a.readings.matches('=').count());
        for pass in 0..2 {
            reading(&mut t, 0);
            assert_eq!(noted(&t), None, "pass {pass}: before any");
            t.set_tx_active(true);
            reading(&mut t, 0);
            assert_eq!(noted(&t), None, "pass {pass}: during it");
            t.set_tx_active(false);
            reading(&mut t, 1);
            assert_eq!(noted(&t), Some(0), "pass {pass}: RX2 is not the one");
            t.sensors_ex_at = Some(Instant::now());
            reading(&mut t, 0);
            assert_eq!(noted(&t), Some(0), "pass {pass}: a plain one beside the extended is not used");
            t.sensors_ex_at = None;
            reading(&mut t, 0);
            reading(&mut t, 0);
            assert_eq!(noted(&t), Some(2), "pass {pass}");
            assert!(said().is_empty(), "pass {pass}: not yet");
            t.after_over.as_mut().unwrap().ended = Instant::now().checked_sub(Duration::from_secs(2)).unwrap();
            reading(&mut t, 0);
            reading(&mut t, 0);
            assert_eq!((noted(&t), said()), (None, vec![3]), "pass {pass}: said, once");
            t.set_tx_active(true);
            t.set_tx_active(false);
            reading(&mut t, 0);
            t.set_tx_active(true);
            assert_eq!((noted(&t), said()), (None, vec![1]), "pass {pass}: the next over came first");
            t.set_tx_active(true);
            assert!(said().is_empty(), "pass {pass}: nothing between them");
            t.set_tx_active(false);
            t.set_tx_active(false);
            t.handle_disconnect();
            assert_eq!((noted(&t), said()), (None, vec![0]), "pass {pass}: the connection gone, none came");
            reading(&mut t, 0);
            t.handle_disconnect();
            assert!(said().is_empty(), "pass {pass}: a later one says nothing about this over");
        }
    }

    /// The power starts anew with each over and each Tune, ours or that of the radio software, and
    /// ends with them and with the connection. Twice.
    #[test]
    fn the_forward_power_starts_anew_with_each_over_and_each_tune() {
        let rt = tokio::runtime::Builder::new_current_thread().enable_time().build().unwrap();
        let mut t = TciConnection::new(None);
        let say = |t: &mut TciConnection, line: &str| rt.block_on(t.handle_notification(crate::tci_parser::parse_tci_text(line).unwrap()));
        let power = |t: &mut TciConnection, w: f32| {
            rt.block_on(t.handle_notification(TciNotification::TxSensors { _receiver: 0, _mic_dbm: 0.0, power_w: w, _peak_w: w, swr: 1.2 }))
        };
        for pass in 0..2 {
            let (tx, _rx) = mpsc::channel::<String>(256);
            (t.connected, t.cmd_tx) = (true, Some(tx));
            // Both receivers said as at connect, so a later report is a change.
            say(&mut t, "tune:0,false");
            say(&mut t, "tune:1,false");
            power(&mut t, 70.0);
            t.set_tx_active(true);
            assert_eq!((t.fwd_power_raw(), t.swr), (0, 1.0), "pass {pass}: a late one from before the over");
            power(&mut t, 80.0);
            assert_eq!(t.fwd_power_raw(), 800);
            t.set_tx_active(false);
            assert_eq!((t.fwd_power_raw(), t.swr), (0, 1.0), "pass {pass}: the over ended");
            power(&mut t, 70.0);
            t.tune_from_us(0, true);
            assert_eq!((t.thetis_trx_and_tune().1, t.fwd_power_raw(), t.swr, t.tune_unsaid.is_some()), (true, 0, 1.0, true), "pass {pass}: our Tune");
            power(&mut t, 0.2);
            assert!(t.tune_unsaid.is_some(), "pass {pass}: no power yet");
            power(&mut t, 50.0);
            assert_eq!((t.fwd_power_raw(), t.swr, t.tune_unsaid.is_some()), (500, 1.2, false));
            say(&mut t, "tune:0,true");
            assert_eq!(t.fwd_power_raw(), 500, "pass {pass}: its echo changes nothing");
            say(&mut t, "tune:0,false");
            assert_eq!((t.thetis_trx_and_tune().1, t.fwd_power_raw(), t.swr, t.tune_unsaid.is_some()), (false, 0, 1.0, false), "pass {pass}");
            power(&mut t, 70.0);
            say(&mut t, "tune:1,true");
            assert_eq!((t.fwd_power_raw(), t.swr, t.tune_unsaid.is_some()), (0, 1.0, true), "pass {pass}: the radio software's own Tune");
            t.set_tx_active(true);
            assert!(t.tune_unsaid.is_none(), "pass {pass}: the power is ours from here");
            t.set_tx_active(false);
            power(&mut t, 40.0);
            t.handle_disconnect();
            assert_eq!((t.fwd_power_raw(), t.swr, t.thetis_trx_and_tune().1, t.tune_unsaid.is_some()), (0, 1.0, false, false), "pass {pass}: the connection gone");
            t.set_tx_active(true);
            power(&mut t, 60.0);
            t.tune_from_us(0, true);
            assert!(t.tune_unsaid.is_none(), "pass {pass}: a Tune during an over of ours");
            assert_eq!((t.fwd_power_raw(), t.swr), (600, 1.2), "pass {pass}: the over goes on, with its power");
            t.tune_from_us(0, false);
            assert_eq!((t.fwd_power_raw(), t.swr), (600, 1.2), "pass {pass}: also when that Tune ends");
            power(&mut t, 40.0);
            t.handle_disconnect();
            assert_eq!(t.fwd_power_raw(), 0, "pass {pass}: gone during an over");
            t.set_tx_active(false);
        }
    }

    /// The SWR that goes out is never under 1.00, whatever is said without a power. And a Tune that
    /// goes with the connection says nothing of its power (a text guard: it is only a log line).
    #[test]
    fn the_swr_is_at_least_one_and_a_lost_connection_is_no_tune_without_power() {
        let mut t = TciConnection::new(None);
        for (said, out) in [(0.0, 100), (f32::NAN, 100), (-1.0, 100), (1.0, 100), (1.26, 126), (2.5, 250)] {
            t.swr = said;
            assert_eq!(t.swr_x100(), out, "{said}");
        }
        let here = sdr_remote_core::source_text::production_code(include_str!("tci.rs"));
        assert_eq!(here.matches("        self.tune_unsaid = None;\n        self.set_tune_active(false);\n        self.forget_power();\n").count(), 1);
    }

    /// The steps are those of the connection that said them: after a drop with everything on, the
    /// next radio software that says only "on" is on its first step, and one that says nothing has
    /// nothing on. Both at connect say theirs, asked for each receiver.
    #[test]
    fn the_nr_and_nb_steps_go_with_the_connection() {
        let rt = tokio::runtime::Builder::new_current_thread().enable_time().build().unwrap();
        let mut t = TciConnection::new(None);
        for session in 0..4 {
            let (tx, mut rx) = mpsc::channel::<String>(256);
            t.connected = true;
            t.cmd_tx = Some(tx);
            let steps = |t: &TciConnection| (t.nr_level, t.rx2_nr_level, t.nb_level, t.rx2_nb_level, t.nb_enable);
            assert_eq!(steps(&t), (0, 0, 0, 0, false), "session {session}: nothing said yet");
            if session % 2 == 0 {
                rt.block_on(t.handle_notification(hpsdr_rs()));
            }
            let mut say = |lines: &[&str]| {
                for line in lines {
                    rt.block_on(t.handle_notification(crate::tci_parser::parse_tci_text(line).unwrap()));
                }
                steps(&t)
            };
            assert_eq!(say(&["rx_nr_enable:0,true", "rx_nr_enable:1,true", "rx_nb_enable:0,true", "rx_nb_enable:1,true"]), (1, 1, 1, 1, true), "session {session}");
            assert_eq!(say(&["rx_nr_enable_ex:0,true,3", "rx_nr_enable_ex:1,true,2", "rx_nb_enable_ex:0,true,2", "rx_nb_enable_ex:1,true,2"]), (3, 2, 2, 2, true), "session {session}");
            while rx.try_recv().is_ok() {}
            rt.block_on(t.send_init_commands());
            let asked: Vec<String> = std::iter::from_fn(|| rx.try_recv().ok()).collect();
            for query in ["rx_nr_enable:0;", "rx_nr_enable:1;", "rx_nb_enable:0;", "rx_nb_enable:1;"] {
                assert_eq!(asked.iter().filter(|c| *c == query).count(), 1, "session {session}: {query}");
            }
            t.handle_disconnect();
        }
    }

    /// CTUN by the route of each receiver, over two connections each of the three radio softwares:
    /// hpsdr-rs gets `rx_ctun_ex` for RX2 only, at the moment it says who it is (after READY), and
    /// RX2 near the edge of its DDC is recentred by switching it off and on; RX1 near its edge gets
    /// nothing. The fork gets ZZCN/ZZCO; stock Thetis nothing at all.
    #[test]
    fn ctun_goes_by_the_route_of_each_receiver() {
        let rt = tokio::runtime::Builder::new_current_thread().enable_time().build().unwrap();
        let mut t = TciConnection::new(None);
        for session in 0..6 {
            let radio = ["hpsdr-rs", "fork", "stock"][session % 3];
            let (tx, mut rx) = mpsc::channel::<String>(256);
            t.connected = true;
            t.cmd_tx = Some(tx);
            assert!(!t.ctun && !t.ctun_rx2, "session {session}: nothing said yet");
            if radio == "fork" {
                t.server_caps.insert("auto_recenter_ex".into());
            }
            let ctun = |rx: &mut mpsc::Receiver<String>| -> Vec<String> {
                std::iter::from_fn(|| rx.try_recv().ok()).filter(|c| c.starts_with("rx_ctun_ex:") || c.starts_with("run_cat_ex:ZZC")).collect()
            };
            rt.block_on(t.handle_notification(TciNotification::Ready));
            if radio == "hpsdr-rs" {
                assert_eq!(ctun(&mut rx), ["rx_ctun_ex:0;", "rx_ctun_ex:1;"], "session {session}: READY asks, hpsdr-rs not known yet");
                rt.block_on(t.handle_notification(hpsdr_rs()));
                assert_eq!(ctun(&mut rx), ["rx_ctun_ex:1,true;"], "session {session}: on for RX2 once it says who it is");
            } else if radio == "fork" {
                assert_eq!(ctun(&mut rx), ["rx_ctun_ex:0;", "rx_ctun_ex:1;", "run_cat_ex:ZZCN1;", "run_cat_ex:ZZCO1;"], "session {session}");
            } else {
                assert_eq!(ctun(&mut rx), ["rx_ctun_ex:0;", "rx_ctun_ex:1;"], "session {session}: asked, never set");
            }
            // What it says at connect, its VFOs included (the last ones of the connection before
            // were elsewhere, so this may be a band jump: drained).
            for line in ["rx_ctun_ex:0,true", "rx_ctun_ex:1,true", "iq_samplerate:384000", "dds:0,3630000", "dds:1,7103000", "vfo:0,0,3630000", "vfo:1,0,7103000"] {
                rt.block_on(t.handle_notification(crate::tci_parser::parse_tci_text(line).unwrap()));
            }
            ctun(&mut rx);
            t.effective_zoom_rx1_cache = Some(10.0);
            t.effective_zoom_rx2_cache = Some(10.0);
            // Within the zone, then 180 kHz from the middle of 384 kHz at zoom 10: near the edge.
            for (receiver, middle) in [(0u32, 3_630_000u64), (1, 7_103_000)] {
                rt.block_on(t.handle_notification(vfo(receiver, 0, middle + 1_000)));
                assert_eq!(ctun(&mut rx), Vec::<String>::new(), "session {session} {radio} rx {receiver}: within the zone");
                rt.block_on(t.handle_notification(vfo(receiver, 0, middle + 180_000)));
                let want: &[&str] = match (radio, receiver) {
                    ("hpsdr-rs", 1) => &["rx_ctun_ex:1,false;", "rx_ctun_ex:1,true;"],
                    ("fork", 0) => &["run_cat_ex:ZZCN0;", "run_cat_ex:ZZCN1;"],
                    ("fork", _) => &["run_cat_ex:ZZCO0;", "run_cat_ex:ZZCO1;"],
                    _ => &[],
                };
                assert_eq!(ctun(&mut rx), want, "session {session} {radio} rx {receiver}: near the edge");
                // What the poll does 200 ms later: the burst is over.
                t.ctun_recenter.tick_flag_clear(Instant::now() + std::time::Duration::from_millis(300));
            }
            // A band jump of RX2, further than its DDC is wide: CTUN on again, then recentred.
            rt.block_on(t.handle_notification(vfo(1, 0, 14_200_000)));
            let want: &[&str] = match radio {
                "hpsdr-rs" => &["rx_ctun_ex:1,true;", "rx_ctun_ex:1,false;", "rx_ctun_ex:1,true;"],
                "fork" => &["run_cat_ex:ZZCN1;", "run_cat_ex:ZZCO1;", "run_cat_ex:ZZCO0;", "run_cat_ex:ZZCO1;"],
                _ => &[],
            };
            assert_eq!(ctun(&mut rx), want, "session {session} {radio}: a band jump of RX2");
            t.handle_disconnect();
            assert!(!t.ctun && !t.ctun_rx2, "session {session}: CTUN goes with the connection");
        }
    }

    /// The rate of RX2: with hpsdr-rs its IQ says it and `iq_samplerate` is RX1's; with Thetis
    /// `iq_samplerate` is both and the IQ changes nothing. Over two connections, the IQ said again
    /// at the first frame of the next one.
    #[test]
    fn the_rate_of_rx2_comes_from_its_iq_with_hpsdr_rs() {
        let rt = tokio::runtime::Builder::new_current_thread().enable_time().build().unwrap();
        let mut t = TciConnection::new(None);
        for session in 0..4 {
            let hpsdr = session % 2 == 0;
            let (tx, _rx) = mpsc::channel::<String>(256);
            t.connected = true;
            t.cmd_tx = Some(tx);
            let say = |t: &mut TciConnection, line: &str| rt.block_on(t.handle_notification(crate::tci_parser::parse_tci_text(line).unwrap()));
            say(&mut t, "iq_samplerate:384000");
            if hpsdr {
                rt.block_on(t.handle_notification(hpsdr_rs()));
            }
            assert_eq!((t.ddc_sample_rate_rx1, t.ddc_sample_rate_rx2), (384_000, 384_000), "session {session}: before the IQ, both");
            t.note_rx2_iq_rate(192_000);
            let rx2 = if hpsdr { 192_000 } else { 384_000 };
            assert_eq!(t.ddc_sample_rate_rx2, rx2, "session {session}: the IQ of RX2");
            say(&mut t, "iq_samplerate:768000");
            assert_eq!(t.ddc_sample_rate_rx1, 768_000, "session {session}: RX1");
            assert_eq!(t.ddc_sample_rate_rx2, if hpsdr { 192_000 } else { 768_000 }, "session {session}: RX2 after a new iq_samplerate");
            t.note_rx2_iq_rate(0);
            assert_ne!(t.ddc_sample_rate_rx2, 0, "session {session}: a rate of 0 is no rate");
            t.handle_disconnect();
        }
    }

    /// A step asked for from here is sent and stands until the radio software says its own. One
    /// that could not be sent, with no connection or with a queue that is full or closed, changes
    /// nothing: the next connection that says only "on" is on its first step. Twice.
    #[test]
    fn a_step_that_was_not_sent_is_not_kept() {
        let rt = tokio::runtime::Builder::new_current_thread().enable_time().build().unwrap();
        let mut t = TciConnection::new(None);
        let steps = |t: &TciConnection| (t.nr_level, t.rx2_nr_level, t.nb_level, t.rx2_nb_level, t.nb_enable);
        type Ask = fn(&mut TciConnection, &tokio::runtime::Runtime, u8);
        let asks: [Ask; 4] = [
            |t, rt, n| rt.block_on(t.set_nr(n)),
            |t, rt, n| rt.block_on(t.set_rx2_nr(n)),
            |t, rt, n| rt.block_on(t.set_nb(n)),
            |t, rt, n| rt.block_on(t.set_rx2_nb(n)),
        ];
        for pass in 0..2 {
            let (tx, mut rx) = mpsc::channel::<String>(256);
            (t.connected, t.cmd_tx) = (true, Some(tx));
            for n in [2, 1, 0, 2] {
                // Off is said to NR with its first step, and to NB with none.
                let nr = if n == 0 { "false,1".to_string() } else { format!("true,{n}") };
                let nb = format!("{},{n}", n > 0);
                let said = [format!("rx_nr_enable_ex:0,{nr};"), format!("rx_nr_enable_ex:1,{nr};"), format!("rx_nb_enable_ex:0,{nb};"), format!("rx_nb_enable_ex:1,{nb};")];
                for (ask, said) in asks.into_iter().zip(said) {
                    ask(&mut t, &rt, n);
                    assert_eq!((rx.try_recv(), rx.try_recv().is_err()), (Ok(said), true), "pass {pass}: step {n}");
                }
                assert_eq!(steps(&t), (n, n, n, n, n > 0), "pass {pass}");
            }
            t.handle_disconnect();
            for ask in asks {
                ask(&mut t, &rt, 2);
            }
            assert_eq!(steps(&t), (0, 0, 0, 0, false), "pass {pass}: no connection");
            for full in [true, false] {
                for ask in asks {
                    let (tx, rx) = mpsc::channel::<String>(1);
                    let mut kept = Some(rx);
                    if full { tx.try_send("waiting".into()).unwrap() } else { kept = None }
                    (t.connected, t.cmd_tx) = (true, Some(tx));
                    ask(&mut t, &rt, 2);
                    assert_eq!((t.connected, steps(&t)), (false, (0, 0, 0, 0, false)), "pass {pass}, full {full}");
                    drop(kept);
                }
            }
            t.connected = true;
            for line in ["rx_nr_enable:0,true", "rx_nr_enable:1,true", "rx_nb_enable:0,true", "rx_nb_enable:1,true"] {
                rt.block_on(t.handle_notification(crate::tci_parser::parse_tci_text(line).unwrap()));
            }
            assert_eq!(steps(&t), (1, 1, 1, 1, true), "pass {pass}: the next says only on");
            t.handle_disconnect();
        }
    }

    /// RX2 on hpsdr-rs is its extra receiver, both ways, and only for the
    /// connection that said so: the next one, after a disconnect, is Thetis
    /// again until it says otherwise (the second session).
    #[test]
    fn rx2_goes_to_the_extra_receiver_of_hpsdr_rs_and_only_there() {
        let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
        let mut t = TciConnection::new(None);
        for session in 0..2 {
            let (tx, mut rx) = mpsc::channel::<String>(256);
            t.connected = true;
            t.cmd_tx = Some(tx);

            // The state dump: vfo:0,1 before app_ex is read as RX2, as for Thetis.
            rt.block_on(t.handle_notification(vfo(0, 1, 7_100_000)));
            assert_eq!(t.vfo_b_freq, 7_100_000, "session {session}");
            rt.block_on(t.set_vfo_b_freq(7_050_000));
            assert_eq!(vfo_lines(&mut rx), vec!["VFO:0,1,7050000;"], "session {session}: not known yet");

            rt.block_on(t.handle_notification(hpsdr_rs()));
            assert_eq!(vfo_lines(&mut rx), vec!["VFO:1,0;"], "session {session}: RX2's own asked for");
            rt.block_on(t.handle_notification(hpsdr_rs()));
            assert!(vfo_lines(&mut rx).is_empty(), "session {session}: asked once");

            rt.block_on(t.handle_notification(vfo(1, 0, 7_078_000)));
            assert_eq!(t.vfo_b_freq, 7_078_000, "session {session}");
            rt.block_on(t.handle_notification(vfo(0, 1, 7_114_000)));
            assert_eq!(t.vfo_b_freq, 7_078_000, "session {session}: the main receiver's VFO B is not RX2");
            rt.block_on(t.set_vfo_b_freq(7_060_000));
            assert_eq!(vfo_lines(&mut rx), vec!["VFO:1,0,7060000;"], "session {session}");

            t.handle_disconnect();
            assert_eq!(t.sdr_identity, crate::tci_parser::SdrIdentity::default(), "session {session}");
        }

        // A sync asked of hpsdr-rs, which does not take it, does not mirror
        // VFO A into RX2; RX2 opening on its own receiver
        // restarts its audio and IQ.
        let (tx, mut rx) = mpsc::channel::<String>(256);
        t.connected = true;
        t.cmd_tx = Some(tx);
        rt.block_on(t.handle_notification(hpsdr_rs()));
        rt.block_on(t.handle_notification(vfo(1, 0, 7_078_000)));
        rt.block_on(t.set_vfo_sync(true));
        assert!(!t.vfo_sync_on, "hpsdr-rs has no VFO sync");
        rt.block_on(t.handle_notification(vfo(0, 0, 3_700_000)));
        assert_eq!(t.vfo_b_freq, 7_078_000, "VFO A did not land in RX2");
        t.audio_started = true;
        while rx.try_recv().is_ok() {}
        rt.block_on(t.handle_notification(TciNotification::RxChannelEnable { receiver: 1, channel: 0, enabled: true }));
        let sent: Vec<String> = std::iter::from_fn(|| rx.try_recv().ok()).collect();
        assert!(sent.iter().any(|c| c == "AUDIO_START:1;") && sent.iter().any(|c| c == "IQ_START:1;"), "{sent:?}");
        // Its main receiver's channel B is not RX2: nothing restarts.
        rt.block_on(t.handle_notification(TciNotification::RxChannelEnable { receiver: 0, channel: 1, enabled: true }));
        let sent: Vec<String> = std::iter::from_fn(|| rx.try_recv().ok()).collect();
        assert!(sent.is_empty(), "rx_channel_enable:0,1 is not RX2 on hpsdr-rs: {sent:?}");
        // 0,0 at connect is not a band.
        rt.block_on(t.handle_notification(TciNotification::TxFilterBandEx { low: 0, high: 0 }));
        assert!(!t.tx_filter_known);
        rt.block_on(t.handle_notification(TciNotification::TxFilterBandEx { low: 50, high: 3000 }));
        assert!(t.tx_filter_known);
        // What goes on the wire for the squelch and the AGC gain, both
        // receivers: dB with its sign, kept in range (the squelch of RX2 went
        // out as the slider until build 4).
        while rx.try_recv().is_ok() {}
        rt.block_on(t.set_sql_level(42));
        rt.block_on(t.set_rx2_sql_level(42));
        rt.block_on(t.set_agc_gain(-10));
        rt.block_on(t.set_rx2_agc_gain(200));
        let sent: Vec<String> = std::iter::from_fn(|| rx.try_recv().ok()).collect();
        assert_eq!(sent, vec!["sql_level:0,-98;", "sql_level:1,-98;", "agc_gain:0,-10;", "agc_gain:1,120;"]);
        assert_eq!((t.sql_level, t.rx2_sql_level, t.agc_gain, t.rx2_agc_gain), (42, 42, -10, 120));
        // The other position of the range for each receiver: a set outside
        // it goes out at the edge, one inside as itself; a report outside it
        // is kept at the edge too.
        rt.block_on(t.set_agc_gain(-50));
        rt.block_on(t.set_rx2_agc_gain(-10));
        let sent: Vec<String> = std::iter::from_fn(|| rx.try_recv().ok()).collect();
        assert_eq!(sent, vec!["agc_gain:0,-20;", "agc_gain:1,-10;"]);
        rt.block_on(t.handle_notification(TciNotification::AgcGain { receiver: 0, gain: 150 }));
        rt.block_on(t.handle_notification(TciNotification::AgcGain { receiver: 1, gain: -60 }));
        assert_eq!((t.agc_gain, t.rx2_agc_gain), (120, -20), "reports kept in range");
        // A Thetis with sync and diversity on, then a disconnect: nothing of it stays.
        t.vfo_sync_on = true;
        t.diversity_enabled = true;
        t.handle_disconnect();
        assert!(!t.vfo_sync_on, "a sync from the last program would mirror VFO A into the next one's RX2");
        assert!(!t.diversity_enabled, "a diversity left on opens the phone's null search under a grey DIV");
        assert!(!t.tx_filter_known && (t.tx_filter_low_hz, t.tx_filter_high_hz) == (0, 0));

        // A Thetis after it: VFO B as always.
        let (tx, mut rx) = mpsc::channel::<String>(256);
        t.connected = true;
        t.cmd_tx = Some(tx);
        rt.block_on(t.handle_notification(vfo(0, 1, 7_120_000)));
        assert_eq!(t.vfo_b_freq, 7_120_000);
        rt.block_on(t.set_vfo_b_freq(7_130_000));
        assert_eq!(vfo_lines(&mut rx), vec!["VFO:0,1,7130000;"]);
    }
}

#[cfg(test)]
mod sensors_ex_tests {
    use super::*;

    /// A Thetis that stops sending the _ex sensors (extensions off, or a stock
    /// Thetis after a fork one) gets its plain ones counted again.
    #[test]
    fn the_extended_sensors_count_only_while_they_keep_coming() {
        let t0 = Instant::now();
        assert!(!sensors_ex_fresh(None, t0), "never seen");
        assert!(sensors_ex_fresh(Some(t0), t0 + std::time::Duration::from_millis(1999)));
        assert!(!sensors_ex_fresh(Some(t0), t0 + SENSORS_EX_FRESH), "stopped: the plain ones count");
    }

    /// The window itself: Thetis sends several per second, and a frozen meter
    /// after the format stops is the fault this closes - not seconds of it
    /// (60 s stayed green).
    #[test]
    fn the_extended_window_is_short() {
        assert!(SENSORS_EX_FRESH >= std::time::Duration::from_millis(500));
        assert!(SENSORS_EX_FRESH <= std::time::Duration::from_secs(3));
    }

    /// A Thetis without the extensions after one with
    /// them, through a reconnect - the field rule of 137. The disconnect
    /// cleared the stamp but kept the extended values, and the getters prefer
    /// those: the meter stood on the old Thetis's last value until a PTT.
    #[test]
    fn a_thetis_that_drops_out_leaves_nothing_of_what_it_was_doing() {
        let mut t = TciConnection::new(None);
        // Every value forget_sensor_values clears, set to something, plus the
        // two flags that decide whether this station is transmitting. Written
        // out one by one because a hand-written list is exactly as complete as
        // the list, and five of these seven lines could be deleted with the
        // whole suite still green.
        t.smeter_raw_dbm = [Some(-50.0), Some(-60.0)];
        t.smeter_direct_dbm = Some(-48.0);
        t.smeter_sig_dbm = Some(-47.0);
        t.smeter_peakbin_dbm = Some(-45.0);
        t.smeter_rx2_direct_dbm = Some(-44.0);
        t.smeter_rx2_sig_dbm = Some(-43.0);
        t.smeter_rx2_peakbin_dbm = Some(-42.0);
        t.thetis_tx_active = true;
        t.tune_active = true;

        t.handle_disconnect();

        assert_eq!(t.smeter_raw_dbm, [None, None], "the spectrum calibration of a Thetis that is gone");
        assert!(t.smeter_direct_dbm.is_none());
        assert!(t.smeter_sig_dbm.is_none());
        assert!(t.smeter_peakbin_dbm.is_none());
        assert!(t.smeter_rx2_direct_dbm.is_none());
        assert!(t.smeter_rx2_sig_dbm.is_none());
        assert!(t.smeter_rx2_peakbin_dbm.is_none());
        assert!(
            !t.thetis_tx_active && !t.tune_active,
            "a TX or TUNE that was on at the moment of the drop would hold the PA guard for good"
        );
        assert!(t.sensors_ex_at.is_none(), "and the extended window closed with it");
    }

    /// The receiver Thetis said it transmits on is kept for the RX-only loop,
    /// which stops a TX Thetis was already making there (build 220); and each
    /// connection is counted, so the DX spots go to a new Thetis again.
    #[test]
    fn thetis_tx_keeps_its_receiver_and_connections_are_counted() {
        let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
        let mut t = TciConnection::new(None);
        // Reports arrive on a link: the poll hands them on only while it stands.
        let _wire = t.set_link_for_test(true, 0);
        rt.block_on(t.handle_notification(TciNotification::Trx { receiver: 1, active: true }));
        assert!(t.thetis_tx_active);
        assert_eq!(t.thetis_tx_receiver, 1);
        rt.block_on(t.handle_notification(TciNotification::Trx { receiver: 0, active: false }));
        assert_eq!(t.thetis_tx_receiver, 1, "an off does not move it");
        rt.block_on(t.handle_notification(TciNotification::Trx { receiver: 0, active: true }));
        assert_eq!(t.thetis_tx_receiver, 0);
        assert_eq!(t.connection_count(), 0);
        // On a position that is already RX-only: the TRX
        // arm answers the "on" and returns, but the receiver is kept, so the
        // loop's stop for a TUNE there goes to the same receiver.
        let blocked = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
        t.set_tx_blocked_handle(blocked);
        // The TRX arm answers on the position (build 31), not on the gate.
        t.set_rx_only_position_handle(std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true)));
        rt.block_on(t.handle_notification(TciNotification::Trx { receiver: 1, active: true }));
        rt.block_on(t.handle_notification(TciNotification::Tune { receiver: 1, active: true }));
        assert_eq!(rx_only_stop_commands(t.thetis_tx_receiver, t.tune_rx)[0], "TRX:1,false;");
        // Thetis answering a run_cat_ex is what makes CAT ZZTI1 a guard (build
        // 221); a new connection asks again.
        assert!(!t.answers_run_cat_ex);
        rt.block_on(t.handle_notification(TciNotification::RunCatExResponse {
            cat_cmd: "ZZFI".to_string(), response: "ZZFI03".to_string(),
        }));
        assert!(t.answers_run_cat_ex);
        t.handle_disconnect();
        assert!(!t.answers_run_cat_ex);
        // What goes out (build 220): `TRX:..,false` on the receiver Thetis named
        // - in Thetis that only drops a TCI PTT - and `tune:..,false` for every
        // receiver that reports TUNE, which does stop a TUNE whoever started it.
        assert_eq!(rx_only_stop_commands(1, [false, false]), vec!["TRX:1,false;".to_string()]);
        assert_eq!(
            rx_only_stop_commands(0, [false, true]),
            vec!["TRX:0,false;".to_string(), "tune:1,false;".to_string()]
        );
        assert_eq!(rx_only_stop_commands(0, [true, false])[1], "tune:0,false;");
        // And each one is sent, from where the loop calls it.
        assert_eq!(
            include_str!("tci.rs").matches("for cmd in rx_only_stop_commands(self.thetis_tx_receiver, self.tune_any_side()) {\n            self.send(&cmd).await;").count(),
            1
        );
        let src = include_str!("tci.rs");
        assert_eq!(src.matches("        self.connected = true;\n        self.connections += 1;\n").count(), 1);
    }

    /// The TX-EQ bypass of a WAV playback turns back on only what it turned
    /// off itself: without an answer to `ZZET` no
    /// `ZZET0` went out, and the end said `ZZET1` anyway - TX-EQ on for an
    /// operator who had it off. An unanswered question goes with its
    /// connection; our own `ZZET0` is kept, so the end still undoes it.
    #[test]
    fn the_txeq_bypass_restores_only_what_it_turned_off() {
        assert_eq!(txeq_bypass_restore(None), None, "no answer: nothing was turned off");
        assert_eq!(txeq_bypass_restore(Some(true)), Some("ZZET1"));
        assert_eq!(txeq_bypass_restore(Some(false)), Some("ZZET0"));

        // With time: READY sends the init commands, which pause between batches.
        let rt = tokio::runtime::Builder::new_current_thread().enable_time().build().unwrap();
        let mut t = TciConnection::new(None);
        rt.block_on(t.thetis_txeq_bypass_begin());
        assert!(t.txeq_bypass_pending);
        t.handle_disconnect();
        assert!(!t.txeq_bypass_pending, "the question went with its connection");
        // Twice, without a restart: the second begin asks again.
        for _ in 0..2 {
            rt.block_on(t.thetis_txeq_bypass_begin());
            rt.block_on(t.handle_notification(TciNotification::RunCatExResponse {
                cat_cmd: "ZZET".to_string(), response: "ZZET0".to_string(),
            }));
            assert!(t.txeq_bypass_active && t.txeq_bypass_saved == Some(false));
            t.handle_disconnect();
            assert!(t.txeq_bypass_active && t.txeq_bypass_saved == Some(false), "our own ZZET0 is kept");
            rt.block_on(t.thetis_txeq_bypass_end());
            assert!(!t.txeq_bypass_active && !t.txeq_bypass_pending && t.txeq_bypass_saved.is_none());
        }
        // What goes out, connected: the question, and at the end no answer
        // means no ZZET at all.
        let (tx, mut rx) = mpsc::channel::<String>(16);
        t.connected = true;
        t.cmd_tx = Some(tx);
        rt.block_on(t.thetis_txeq_bypass_begin());
        rt.block_on(t.thetis_txeq_bypass_end());
        let mut sent = Vec::new();
        while let Ok(c) = rx.try_recv() {
            sent.push(c);
        }
        assert_eq!(sent.iter().filter(|c| c.contains("ZZET")).count(), 1, "only the question: {sent:?}");
        assert!(!sent.iter().any(|c| c.contains("ZZET1") || c.contains("ZZET0")), "{sent:?}");

        // Build 224: a playback that ends while TCI is down
        // keeps what to restore, and the next connection restores it at READY
        // - once, also when a second READY comes. Twice, without a restart.
        for _ in 0..2 {
            let (tx, mut rx) = mpsc::channel::<String>(256);
            t.connected = true;
            t.cmd_tx = Some(tx);
            rt.block_on(t.thetis_txeq_bypass_begin());
            rt.block_on(t.handle_notification(TciNotification::RunCatExResponse {
                cat_cmd: "ZZET".to_string(), response: "ZZET1".to_string(),
            }));
            t.handle_disconnect();
            rt.block_on(t.thetis_txeq_bypass_end());
            assert_eq!(t.txeq_restore_due, Some(true), "nothing could go out");
            // A connection that drops again before READY keeps it.
            t.connected = true;
            t.handle_disconnect();
            assert_eq!(t.txeq_restore_due, Some(true), "kept until a READY");
            let (tx, mut rx2) = mpsc::channel::<String>(256);
            t.connected = true;
            t.cmd_tx = Some(tx);
            rt.block_on(t.handle_notification(TciNotification::Ready));
            rt.block_on(t.handle_notification(TciNotification::Ready));
            let mut sent = Vec::new();
            while let Ok(c) = rx2.try_recv() {
                sent.push(c);
            }
            assert_eq!(sent.iter().filter(|c| c.contains("ZZET1")).count(), 1, "{sent:?}");
            assert!(!sent.iter().any(|c| c.contains("ZZET0")), "{sent:?}");
            assert_eq!(t.txeq_restore_due, None);
            while rx.try_recv().is_ok() {}
            t.handle_disconnect();
        }
        // Connected at the end: restored at once, nothing kept.
        let (tx, _rx) = mpsc::channel::<String>(256);
        t.connected = true;
        t.cmd_tx = Some(tx);
        rt.block_on(t.thetis_txeq_bypass_begin());
        rt.block_on(t.handle_notification(TciNotification::RunCatExResponse {
            cat_cmd: "ZZET".to_string(), response: "ZZET0".to_string(),
        }));
        rt.block_on(t.thetis_txeq_bypass_end());
        assert_eq!(t.txeq_restore_due, None);
        let src = include_str!("tci.rs");
        // rfind: this test names the same line, above the function.
        let end = &src[src.rfind("pub async fn thetis_txeq_bypass_end(&mut self) {").unwrap()..];
        let end = &end[..end.find("\n    }\n").unwrap()];
        assert_eq!(end.matches("match txeq_bypass_restore(saved) {").count(), 1);
        assert!(!end.contains("unwrap_or"), "no default to on");
    }

    /// A restore that was due when a new playback starts (build 225):
    /// Thetis still holds our own ZZET0, so its answer is not the
    /// operator's state - the restore that was due is. Three orders: the
    /// answer before READY, READY before the answer, and a question that went
    /// nowhere.
    #[test]
    fn a_restore_that_was_due_is_the_operators_state_for_the_next_playback() {
        let rt = tokio::runtime::Builder::new_current_thread().enable_time().build().unwrap();
        let answer = |t: &mut TciConnection, rt: &tokio::runtime::Runtime, r: &str| {
            rt.block_on(t.handle_notification(TciNotification::RunCatExResponse {
                cat_cmd: "ZZET".to_string(), response: r.to_string(),
            }));
        };
        let zzet = |rx: &mut mpsc::Receiver<String>| {
            let mut v = Vec::new();
            while let Ok(c) = rx.try_recv() {
                if c.contains("ZZET1") || c.contains("ZZET0") {
                    v.push(if c.contains("ZZET1") { "ZZET1" } else { "ZZET0" });
                }
            }
            v
        };

        // The answer before READY.
        let mut t = TciConnection::new(None);
        let (tx, mut rx) = mpsc::channel::<String>(256);
        t.txeq_restore_due = Some(true);
        t.connected = true;
        t.cmd_tx = Some(tx);
        rt.block_on(t.thetis_txeq_bypass_begin());
        answer(&mut t, &rt, "ZZET0");
        assert_eq!(t.txeq_bypass_saved, Some(true), "the restore that was due, not our own ZZET0");
        assert_eq!(t.txeq_restore_due, None);
        rt.block_on(t.handle_notification(TciNotification::Ready));
        rt.block_on(t.thetis_txeq_bypass_end());
        assert_eq!(zzet(&mut rx), vec!["ZZET0", "ZZET1"], "off for the playback, on at its end");

        // READY before the answer.
        let mut t = TciConnection::new(None);
        let (tx, mut rx) = mpsc::channel::<String>(256);
        t.txeq_restore_due = Some(true);
        t.connected = true;
        t.cmd_tx = Some(tx);
        rt.block_on(t.thetis_txeq_bypass_begin());
        rt.block_on(t.handle_notification(TciNotification::Ready));
        answer(&mut t, &rt, "ZZET0");
        assert_eq!(t.txeq_bypass_saved, Some(true));
        assert_eq!(t.txeq_restore_due, None);
        rt.block_on(t.thetis_txeq_bypass_end());
        assert_eq!(zzet(&mut rx), vec!["ZZET1", "ZZET0", "ZZET1"], "restored at READY, off, on at the end");

        // A question that went nowhere (asked while TCI was down).
        let mut t = TciConnection::new(None);
        t.txeq_restore_due = Some(true);
        rt.block_on(t.thetis_txeq_bypass_begin());
        let (tx, mut rx) = mpsc::channel::<String>(256);
        t.connected = true;
        t.cmd_tx = Some(tx);
        rt.block_on(t.handle_notification(TciNotification::Ready));
        rt.block_on(t.thetis_txeq_bypass_end());
        assert_eq!(zzet(&mut rx), vec!["ZZET1"], "restored at READY and nothing after");
        assert_eq!(t.txeq_restore_due, None, "said once");
        rt.block_on(t.handle_notification(TciNotification::Ready));
        assert!(zzet(&mut rx).is_empty(), "not again at the next READY");
    }

    /// A restore READY already sent, kept for the answer to a question that
    /// went nowhere, falls with its connection:
    /// after a second drop the next READY no longer says it, over whatever
    /// the operator chose in between. One not sent yet stays.
    #[test]
    fn a_restore_sent_at_ready_is_not_said_again_after_a_second_drop() {
        let rt = tokio::runtime::Builder::new_current_thread().enable_time().build().unwrap();
        let zzet = |rx: &mut mpsc::Receiver<String>| {
            let mut v = Vec::new();
            while let Ok(c) = rx.try_recv() {
                if c.contains("ZZET1") || c.contains("ZZET0") {
                    v.push(if c.contains("ZZET1") { "ZZET1" } else { "ZZET0" });
                }
            }
            v
        };
        let connect = |t: &mut TciConnection| {
            let (tx, rx) = mpsc::channel::<String>(256);
            t.connected = true;
            t.cmd_tx = Some(tx);
            rx
        };

        // Sent at READY, then a drop: gone.
        let mut t = TciConnection::new(None);
        t.txeq_restore_due = Some(true);
        rt.block_on(t.thetis_txeq_bypass_begin());
        let mut rx = connect(&mut t);
        rt.block_on(t.handle_notification(TciNotification::Ready));
        assert_eq!(zzet(&mut rx), vec!["ZZET1"], "restored at READY");
        assert_eq!(t.txeq_restore_due, Some(true), "kept for the answer");
        t.handle_disconnect();
        assert_eq!(t.txeq_restore_due, None, "that answer cannot come any more");
        let mut rx = connect(&mut t);
        rt.block_on(t.handle_notification(TciNotification::Ready));
        assert!(zzet(&mut rx).is_empty(), "not said again over the operator");

        // Twice in a row: the drop says it once and the next READY nothing.
        t.handle_disconnect();
        assert_eq!(t.txeq_restore_due, None);

        // Not sent yet (a drop before READY): it stays for the next READY.
        let mut t = TciConnection::new(None);
        t.txeq_restore_due = Some(false);
        rt.block_on(t.thetis_txeq_bypass_begin());
        t.handle_disconnect();
        assert_eq!(t.txeq_restore_due, Some(false), "nothing went out yet");
        let mut rx = connect(&mut t);
        rt.block_on(t.handle_notification(TciNotification::Ready));
        assert_eq!(zzet(&mut rx), vec!["ZZET0"], "said at the first READY that came");
    }

    #[test]
    fn a_new_thetis_without_extensions_after_one_with_moves_the_meter() {
        let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
        let mut t = TciConnection::new(None);
        rt.block_on(t.handle_notification(TciNotification::RxChannelSensors {
            receiver: 0, channel: 0, dbm: -50.0, dbm_sig: Some(-48.0), dbm_peakbin: Some(-45.0),
        }));
        assert!(t.smeter_direct_dbm.is_some() && t.smeter_raw_dbm[0].is_some());
        t.handle_disconnect();
        rt.block_on(t.handle_notification(TciNotification::RxChannelSensors {
            receiver: 0, channel: 0, dbm: -100.0, dbm_sig: None, dbm_peakbin: None,
        }));
        assert!(t.smeter_direct_dbm.is_none(), "the old Thetis's value no longer stands in for the meter");
        assert!(t.smeter_raw_dbm[0].is_none(), "nor for the spectrum calibration");
        // And the new connection counts a plain message at once: the stamp went
        // with the disconnect.
        assert_eq!(t.smeter_window.len(), 1, "the plain message was not ignored");
    }

    #[test]
    fn a_sensor_message_does_one_of_four_things() {
        let t0 = Instant::now();
        let later = t0 + SENSORS_EX_FRESH;
        assert_eq!(sensor_use(true, None, t0), SensorUse::Extended { newly: true });
        assert_eq!(sensor_use(true, Some(t0), t0), SensorUse::Extended { newly: false });
        assert_eq!(sensor_use(false, Some(t0), t0), SensorUse::IgnorePlain);
        assert_eq!(sensor_use(false, Some(t0), later), SensorUse::PlainAfterExtendedStopped, "forget the cached values");
        assert_eq!(sensor_use(false, None, later), SensorUse::Plain, "once: the stamp went with them");
    }
}

impl TciConnection {
    /// Inject the shared TX-blocked flag from `PttController`. Used
    /// in the TRX-notification handler to immediately cancel Thetis-direct PTT
    /// on an RX-only position.
    pub fn set_tx_blocked_handle(&mut self, flag: Arc<AtomicBool>) {
        self.tx_blocked = flag;
    }

    /// The shared "the position is RX-only" flag (`PttController`).
    pub fn set_rx_only_position_handle(&mut self, flag: Arc<AtomicBool>) {
        self.rx_only_position = flag;
    }

    pub fn new(addr: Option<&str>) -> Self {
        // Cold-boot defensiveness: on Windows, Instant::now() reflects QPC ticks
        // since system boot. If the server starts within ~60s of cold-boot, the
        // raw `Instant::now() - Duration::from_secs(N)` operator panics with
        // "overflow when subtracting duration from instant" (fix verified
        // 2026-05-05). Use
        // checked_sub with Instant::now() fallback to keep the field safely-set
        // before any real timing-comparison happens at runtime.
        Self {
            addr: addr.unwrap_or(DEFAULT_TCI_ADDR).to_string(),
            enabled: addr.is_some(),
            cmd_tx: None,
            bin_tx: None,
            notify_rx: None,
            connected: false,
            last_connect_attempt: Instant::now()
                .checked_sub(std::time::Duration::from_secs(10))
                .unwrap_or_else(Instant::now),
            vfo_a_freq: 0,
            vfo_a_mode: 0,
            asked_mode_a: None,
            smeter_window: VecDeque::with_capacity(4),
            smeter_direct_dbm: None,
            smeter_sig_dbm: None,
            smeter_peakbin_dbm: None,
            power_on: false,
            tx_profile: 0,
            nr_level: 0,
            anf_on: false,
            drive_level: 0,
            rx_af_gain: 100,
            first_trx: FirstReport::default(),
            first_tune: FirstReport::default(),
            we_tune: TuneIntent::default(),
            tx_active: false,
            fwd_power: PowerHold::default(),
            swr: 1.0,
            filter_low_hz: 0,
            filter_high_hz: 0,
            ctun: false,
            ctun_rx2: false,
            dds_freq: [0; 2],
            vfo_b_freq: 0,
            vfo_b_mode: 0,
            asked_mode_b: None,
            rx2_af_gain: 100,
            volume_trail: Default::default(),
            smeter_rx2_window: VecDeque::with_capacity(4),
            smeter_rx2_direct_dbm: None,
            smeter_rx2_sig_dbm: None,
            smeter_rx2_peakbin_dbm: None,
            sensors_ex_at: None,
            rx2_nr_level: 0,
            rx2_anf_on: false,
            rx2_agc_mode: 3,
            rx2_agc_gain: 80,
            rx2_sql_enable: false,
            rx2_sql_level: 0,
            rx2_nb_level: 0,
            rx2_binaural: false,
            rx2_apf_enable: false,
            rx2_vfo_lock: false,
            filter_rx2_low_hz: 0,
            filter_rx2_high_hz: 0,
            filter_index: 3,
            filter_rx2_index: 3,
            fm_deviation: 1,
            thetis_txeq: true,
            txeq_bypass_saved: None,
            txeq_bypass_pending: false,
            txeq_bypass_active: false,
            txeq_restore_due: None,
            txeq_restore_sent: false,
            mon_on: false,
            vfo_sync_on: false,
            agc_mode: 3,
            agc_gain: 80,
            rit_enable: false,
            rit_offset: 0,
            xit_enable: false,
            xit_offset: 0,
            sql_enable: false,
            sql_level: 0,
            nb_enable: false,
            nb_level: 0,
            agc_auto_rx1: false,
            agc_auto_rx2: false,
            diversity_sweep_result: None,
            diversity_auto_progress: None,
            diversity_auto_done: None,
            cw_keyer_speed: 20,
            vfo_lock: false,
            binaural: false,
            apf_enable: false,
            mute: false,
            rx_mute: false,
            nf_enable: false,
            rx2_nf_enable: false,
            rx_balance: 0,
            tune_active: false,
            tune_unsaid: None,
            after_over: None,
            tune_rx: [false; 2],
            tune_ours: [false; 2],
            tune_drive: 0,
            mon_volume: -40,
            meter_cal_offset: [0.0; 2],
            xvtr_gain_offset: [0.0; 2],
            six_m_gain_offset: [0.0; 2],
            smeter_raw_dbm: [None; 2],
            s9_frequency_hz: 50_000_000, // IARU Region 1 default; overridden by s9_frequency_ex push when the fork is active
            tx_profile_names: Vec::new(),
            tx_profile_name: String::new(),
            rx1_audio_rx: None,
            rx2_audio_rx: None,
            bin_r_audio_rx: None,
            tx_audio_tx: None,
            tx_ring_level: None,
            tx_lead: None,
            tx_off_count: Arc::new(AtomicU64::new(0)),
            tx_keyed_here: Arc::new(AtomicBool::new(false)),
            tx_audio_dropped: 0,
            tx_audio_last_gone: false,
            audio_started: false,
            iq_rx1_rx: None,
            iq_rx2_rx: None,
            iq_started: false,
            iq_sample_rate: 384_000,
            step_att_rx1: 0,
            step_att_rx2: 0,
            step_att_enabled_rx1: false,
            step_att_enabled_rx2: false,
            preamp_att_rx1: 0,
            preamp_att_rx2: 0,
            tx_filter_low_hz: 0,
            tx_filter_high_hz: 0,
            tx_filter_known: false,
            ddc_sample_rate_rx1: 0,
            ddc_sample_rate_rx2: 0,
            ddc_sample_rates: Vec::new(),
            diversity_enabled: false,
            rx_only: false,
            diversity_ref: 0,
            diversity_source: 0,
            diversity_gain_rx1: 1000,
            diversity_gain_rx2: 1000,
            diversity_gain_multi: 100,  // 1.00x default (matches DiversityForm spinner default)
            diversity_phase: 0,
            server_caps: HashSet::new(),
            sdr_identity: Default::default(),
            last_filter_preset_poll: Instant::now()
                .checked_sub(std::time::Duration::from_secs(60))
                .unwrap_or_else(Instant::now),
            last_dds_poll: Instant::now(),
            ctun_recenter: crate::ctun_recenter::CtunRecenterState::new(),
            prev_tx_active_for_ctun: false,
            prev_vfo_a_for_ctun: 0,
            prev_vfo_b_for_ctun: 0,
            effective_zoom_rx1_cache: None,
            effective_zoom_rx2_cache: None,
            thetis_tx_active: false,
            trx_line: TrxLine::default(),
            thetis_tx_receiver: 0,
            connections: 0,
            answers_run_cat_ex: false,
            tx_blocked: Arc::new(AtomicBool::new(false)),
            rx_only_position: Arc::new(AtomicBool::new(false)),
            thetis_trx_rx: [false; 2],
        }
    }

    /// Check if connection attempt is needed. Returns the WS URL if so.
    /// Updates the rate-limit timer.
    pub fn needs_connect_info(&mut self) -> Option<String> {
        if !self.enabled {
            return None;
        }
        if self.connected {
            return None;
        }
        if self.last_connect_attempt.elapsed().as_secs() < 1 {
            return None;
        }
        self.last_connect_attempt = Instant::now();
        Some(format!("ws://{}", self.addr))
    }

    /// Accept an established WebSocket connection from the background connector.
    pub fn accept_stream(
        &mut self,
        ws_stream: tokio_tungstenite::WebSocketStream<
            tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>,
        >,
    ) {
        let (ws_write, ws_read) = ws_stream.split();

        let (cmd_tx, cmd_rx) = mpsc::channel::<String>(64);
        let (bin_tx, bin_rx) = mpsc::channel::<Vec<u8>>(32);
        let (notify_tx, notify_rx) = mpsc::channel::<TciNotification>(256);
        let (rx1_audio_tx, rx1_audio_rx) = mpsc::channel::<Vec<f32>>(RX_AUDIO_QUEUE_MESSAGES);
        let (rx2_audio_tx, rx2_audio_rx) = mpsc::channel::<Vec<f32>>(RX_AUDIO_QUEUE_MESSAGES);
        let (bin_r_audio_tx, bin_r_audio_rx) = mpsc::channel::<Vec<f32>>(RX_AUDIO_QUEUE_MESSAGES);
        // Bounded in time, not in messages (`iq_queue`, build 8 of 2.14.4).
        let (iq_rx1_tx, iq_rx1_rx) = crate::iq_queue::iq_queue();
        let (iq_rx2_tx, iq_rx2_rx) = crate::iq_queue::iq_queue();

        self.cmd_tx = Some(cmd_tx);
        self.bin_tx = Some(bin_tx);
        self.notify_rx = Some(notify_rx);
        self.rx1_audio_rx = Some(rx1_audio_rx);
        self.rx2_audio_rx = Some(rx2_audio_rx);
        self.bin_r_audio_rx = Some(bin_r_audio_rx);
        self.iq_rx1_rx = Some(iq_rx1_rx);
        self.iq_rx2_rx = Some(iq_rx2_rx);
        self.connected = true;
        self.connections += 1;
        // A report that came in after the last connection ended is not this
        // one's: its own report at connect gives the first line.
        self.volume_trail = Default::default();

        tokio::spawn(tci_writer_task(ws_write, cmd_rx, bin_rx));

        let (tx_audio_tx, tx_audio_rx) = mpsc::channel::<Vec<f32>>(64);
        self.tx_audio_tx = Some(tx_audio_tx);
        let tx_ring_level = Arc::new(AtomicUsize::new(0));
        self.tx_ring_level = Some(tx_ring_level.clone());
        // No lead until the radio software says who it is (`Identity`).
        let tx_lead = Arc::new(AtomicUsize::new(0));
        self.tx_lead = Some(tx_lead.clone());

        let chrono_bin_tx = self.bin_tx.clone().unwrap();
        tokio::spawn(tci_reader_task(
            ws_read,
            notify_tx,
            rx1_audio_tx,
            rx2_audio_tx,
            bin_r_audio_tx,
            iq_rx1_tx,
            iq_rx2_tx,
            tx_audio_rx,
            chrono_bin_tx,
            tx_ring_level,
            tx_lead,
            self.tx_off_count.clone(),
            self.tx_keyed_here.clone(),
        ));

        info!("TCI: WebSocket connected to ws://{}", self.addr);
    }

    /// Send a TCI text command (e.g. "VFO:0,0,14200000;")
    pub async fn send(&mut self, cmd: &str) {
        // The RX-only gate, for every command to the radio software whichever
        // path sent it: on a blocked position nothing that keys the
        // transmitter or lifts the radio's own receive-only goes out.
        if self.tx_blocked.load(Ordering::Relaxed) && keys_the_transmitter(cmd) {
            warn!("TCI {} refused: {}", cmd.trim_end_matches(';'), crate::ptt::TX_BLOCKED_WHY);
            return;
        }
        if self.rx_only_position.load(Ordering::Relaxed) && lifts_receive_only(cmd) {
            warn!("TCI {} refused: the Amplitec position is RX-only", cmd.trim_end_matches(';'));
            return;
        }
        // The bookkeeping below reads every command of a frame, as the gate does.
        let parts = || cmd.split(';').map(str::trim).filter(|p| !p.is_empty());
        if parts().any(is_trx_off) {
            // Before it goes out: the reader drops what waits (build 196).
            self.tx_off_count.fetch_add(1, Ordering::Relaxed);
        }
        // Our own TUNE off, whichever path sent it - and before the connection
        // is checked: a TUNE off said while TCI is gone is still what we want,
        // and left out it let a carrier stand after the reconnect.
        for part in parts() {
            if let Some((_, false)) = tune_command(part) {
                self.we_tune.sent(part);
            }
        }
        if !self.connected {
            return; // Not connected, skip (connection managed by background task)
        }
        let Some(ref tx) = self.cmd_tx else {
            return;
        };
        // Log non-trivial commands (skip high-frequency sensor/audio cmds
        // and the 2-second ZZFI/ZZFJ filter-preset polls which would
        // otherwise dominate the log).
        if !cmd.starts_with("AUDIO") && !cmd.starts_with("IQ")
            && !cmd.starts_with("RX_SENSORS") && !cmd.starts_with("TX_SENSORS")
            && !cmd.starts_with("VOLUME:") && !cmd.starts_with("tx_profiles")
            && !cmd.starts_with("run_cat_ex:ZZFI") && !cmd.starts_with("run_cat_ex:ZZFJ")
            && !cmd.starts_with("dds:") {
            debug!("TCI send: {}", cmd.trim_end_matches(';'));
        }
        if tx.try_send(cmd.to_string()).is_err() {
            warn!("TCI cmd channel full or closed, disconnecting");
            self.handle_disconnect();
            return;
        }
        // Our own TUNE is on the air from the moment it goes out, whichever
        // path sent it (a client, the antenna tuner, the RF2K-S), without
        // waiting for Thetis to report it. An on counts as ours only once it
        // was handed on: one said while TCI is gone, or one the writer could
        // not take, would make a TUNE Thetis reports at the reconnect look
        // like our own.
        for part in parts() {
            if let Some((receiver, on)) = tune_command(part) {
                if on {
                    self.we_tune.sent(part);
                }
                self.tune_from_us(receiver, on);
            }
        }
    }

    /// Begin the Thetis TX-EQ bypass for WAV-playback to the main radio.
    /// Queries the current ZZET state; the RunCatExResponse handler snapshots
    /// it and then turns TX-EQ off. Idempotent while a bypass is active/pending.
    pub async fn thetis_txeq_bypass_begin(&mut self) {
        if self.txeq_bypass_active || self.txeq_bypass_pending {
            return;
        }
        self.txeq_bypass_pending = true;
        self.run_cat("ZZET").await;
    }

    /// End the bypass: restore TX-EQ to the snapshotted prior state. Without
    /// one the query never answered and no `ZZET0` went out, so nothing is
    /// restored (it said `ZZET1` then).
    pub async fn thetis_txeq_bypass_end(&mut self) {
        if !self.txeq_bypass_active && !self.txeq_bypass_pending {
            return;
        }
        let saved = self.txeq_bypass_saved;
        self.txeq_bypass_pending = false;
        self.txeq_bypass_active = false;
        self.txeq_bypass_saved = None;
        match txeq_bypass_restore(saved) {
            // Nothing can go out: kept for the next connection (build 224).
            Some(cmd) if !self.connected => {
                self.txeq_restore_due = saved;
                info!(
                    "Thetis TXEQ bypass end: TCI down, TX-EQ back to {} at the next connection",
                    if cmd == "ZZET1" { "on" } else { "off" }
                );
            }
            Some(cmd) => {
                self.run_cat(cmd).await;
                info!("Thetis TXEQ bypass end: restored to {}", if cmd == "ZZET1" { "on" } else { "off" });
            }
            None => {
                // A state kept at READY for this question's answer went out
                // there already (build 225).
                if self.connected {
                    self.txeq_restore_due = None;
                    self.txeq_restore_sent = false;
                }
                info!("Thetis TXEQ bypass end: no answer to ZZET, TX-EQ left as it is")
            }
        }
    }

    /// Called periodically (from safety check) to drain notifications and update state.
    /// Replaces CatConnection::poll_and_parse().
    pub async fn poll_and_parse(&mut self) {
        if !self.connected {
            return;
        }

        // Drain all pending notifications into a local vec to avoid double borrow
        let mut notifications = Vec::new();
        let mut reader_gone = false;
        if let Some(ref mut rx) = self.notify_rx {
            loop {
                match rx.try_recv() {
                    Ok(notif) => notifications.push(notif),
                    Err(mpsc::error::TryRecvError::Empty) => break,
                    // The reader task is gone, whatever it managed to say on
                    // its way out. This is the disconnect that does not depend
                    // on a message getting through (seen on build 69: a stream
                    // that ends without a Close frame sent nothing at all).
                    Err(mpsc::error::TryRecvError::Disconnected) => {
                        reader_gone = true;
                        break;
                    }
                }
            }
        }
        for notif in notifications {
            // A report that ended the connection (its answer could not be
            // handed on) ends the drain too: what follows it is of a Thetis
            // that is gone, and would be written over what the end cleared.
            if !self.connected {
                break;
            }
            self.handle_notification(notif).await;
        }
        let now = Instant::now();
        for (rx, trail) in self.volume_trail.iter_mut().enumerate() {
            if let Some(line) = trail.settled(now) {
                info!("RX{} volume: {}", rx + 1, line);
            }
        }
        // Only if the Disconnected notification in the same drain did not
        // already do it: handle_disconnect() clears `connected`, so this is the
        // "exactly once" asked for on build 71, not a second pass.
        if reader_gone && self.connected {
            warn!("TCI: reader task ended without a word; treating it as a disconnect");
            self.handle_disconnect();
        }

        // DDC centre refresh. `dds` is a push-on-change notification, so a push
        // missed at connect - or simply not sent in some states - leaves the
        // stored centre stale for as long as the session lasts. Nothing else
        // corrects it: with CTUN on the centre deliberately does not follow the
        // VFO, so the wrong value survives every retune. The VRX channelizer
        // picks its bins against that centre, which is heard as a channel that
        // is permanently distorted while the spectrum - drawn against the same
        // wrong centre - still looks healthy. Asking for it costs two short
        // commands and makes the state self-correcting.
        if self.power_on && self.last_dds_poll.elapsed() >= std::time::Duration::from_secs(5) {
            self.last_dds_poll = Instant::now();
            self.send("dds:0;").await;
            self.send("dds:1;").await;
        }

        // Filter preset index (ZZFI/ZZFJ) is not pushed by stock v2.10.3.14.
        // Poll every 2 s via run_cat_ex over TCI - replaces the legacy aux CAT poll.
        // Skip when fork advertises rx_filter_preset_ex: native push covers the same data.
        if self.power_on
            && !self.has_cap("rx_filter_preset_ex")
            && self.last_filter_preset_poll.elapsed() >= std::time::Duration::from_secs(2)
        {
            self.last_filter_preset_poll = Instant::now();
            self.run_cat("ZZFI").await;
            self.run_cat("ZZFJ").await;
        }

        // TL2-1 ctun-auto-recenter: tick flag-clear timers. Cheap, runs every poll.
        self.ctun_recenter.tick_flag_clear(Instant::now());

        // TL2-1 ctun-auto-recenter: PTT-off transition forces eval.
        // Otherwise the user must press buttons to recenter after a long TX period with VFO out of zone.
        if self.detect_ptt_off_transition() {
            log::debug!("TCI: ctun PTT-off transition; forcing trigger-eval");
            let zr1 = self.effective_zoom_rx1_cache;
            let zr2 = self.effective_zoom_rx2_cache;
            self.trigger_eval_and_act_rx1(zr1).await;
            self.trigger_eval_and_act_rx2(zr2).await;
        }
    }

    // ===== TL2-1 ctun-auto-recenter: trigger evaluation + action =====

    /// How CTUN of receiver `rx` is switched on this connection.
    pub(crate) fn ctun_route(&self, rx: u8) -> crate::ctun_recenter::CtunRoute {
        crate::ctun_recenter::ctun_route(self.has_cap("auto_recenter_ex"), self.sdr_identity.is_hpsdr_rs(), rx)
    }

    /// Switch CTUN of receiver `rx` on or off by its route; nothing without one. The one place a
    /// CTUN command is written.
    async fn send_ctun(&mut self, rx: u8, on: bool) {
        use crate::ctun_recenter::CtunRoute;
        match self.ctun_route(rx) {
            // RX2 is ZZCO, not ZZCP: ZZCP is the compander.
            CtunRoute::ForkCat => self.run_cat(match (rx, on) {
                (0, true) => "ZZCN1",
                (0, false) => "ZZCN0",
                (_, true) => "ZZCO1",
                (_, false) => "ZZCO0",
            }).await,
            CtunRoute::Tci => self.send(&format!("rx_ctun_ex:{rx},{on};")).await,
            CtunRoute::None => {}
        }
    }

    /// Force CTUN-ON for RX1 + RX2, each by its route. Idempotent.
    /// Called at init (Ready), when the radio software says it is hpsdr-rs (after READY), and on
    /// band-switch detection.
    pub async fn force_ctun_on_if_capable(&mut self) {
        if self.ctun_route(0) == crate::ctun_recenter::CtunRoute::ForkCat && !self.ctun_recenter.fork_active_logged {
            info!("TCI: ThetisLink ctun-extension active; Thetis recenter logic disabled (cap auto_recenter_ex)");
            self.ctun_recenter.fork_active_logged = true;
        }
        self.send_ctun(0, true).await;
        self.send_ctun(1, true).await;
    }

    /// Lazy-ensure: on a VFO-event on a specific RX, check whether CTUN is ON.
    /// If not (operator manually turned CTUN off, or Thetis-init had it off):
    /// send ZZCN1 (RX1) or ZZCO1 (RX2) and update cache.
    /// Idempotent: when CTUN already ON -> no-op. Cap-gated.
    async fn ensure_ctun_on_for_rx(&mut self, rx_index: u8) {
        if !self.ctun_route(rx_index).can_recenter() {
            return;
        }
        match rx_index {
            0 if !self.ctun => {
                debug!("TCI: ctun rx=0 was off; forcing ON before VFO-event eval");
                self.send_ctun(0, true).await;
                self.ctun = true; // optimistic; rx_ctun_ex push confirms later
            }
            1 if !self.ctun_rx2 => {
                debug!("TCI: ctun rx=1 was off; forcing ON before VFO-event eval");
                self.send_ctun(1, true).await;
                self.ctun_rx2 = true;
            }
            _ => {}
        }
    }

    /// Trigger-eval + recenter-action for RX1. Called from network.rs after every
    /// vfo-event or zoom-change. `effective_zoom` is None with 0 spectrum-clients.
    /// Combine TL-server PTT with Thetis-originated TRX so that external PTT
    /// (footswitch, VOX, manual TX-button) also blocks recenter.
    pub async fn trigger_eval_and_act_rx1(&mut self, effective_zoom: Option<f32>) {
        let any_tx = self.transmitting_for_ctun();
        let result = crate::ctun_recenter::evaluate_trigger(
            0,
            self.ctun_route(0).can_recenter(),
            effective_zoom,
            self.vfo_a_freq,
            self.dds_freq[0],
            self.ddc_sample_rate_rx1,
            any_tx,
            &self.ctun_recenter.rx1,
        );
        self.ctun_recenter.rx1.last_eval = Some(result);
        if result.decision == crate::ctun_recenter::TriggerDecision::Trigger {
            self.execute_recenter_rx1().await;
        }
    }

    /// Trigger-eval + recenter-action for RX2.
    pub async fn trigger_eval_and_act_rx2(&mut self, effective_zoom: Option<f32>) {
        let any_tx = self.transmitting_for_ctun();
        let result = crate::ctun_recenter::evaluate_trigger(
            1,
            self.ctun_route(1).can_recenter(),
            effective_zoom,
            self.vfo_b_freq,
            self.dds_freq[1],
            self.ddc_sample_rate_rx2,
            any_tx,
            &self.ctun_recenter.rx2,
        );
        self.ctun_recenter.rx2.last_eval = Some(result);
        if result.decision == crate::ctun_recenter::TriggerDecision::Trigger {
            self.execute_recenter_rx2().await;
        }
    }

    /// Recenter-burst RX1: ZZCN0 -> 50ms -> ZZCN1. Sets per-RX flag for 200ms.
    /// Note: PTT-on during this burst completes within the flag-window (no
    /// abort-path). Inconsistent CTUN-state between ZZCN0 and ZZCN1 is riskier
    /// than a short ZZCN1-during-TX-glitch. `&mut self`-borrow + tokio::sleep
    /// guarantees that no other recenter-action can interrupt the burst.
    ///
    /// **VFO sync coalesce:** when Thetis-side VFO sync is ON, this
    /// burst also does the RX2-CTUN-toggle interleaved. Both CTUN-ON commands
    /// therefore fire <1 ms apart at Thetis, so both DDCs recenter on
    /// the same "current VFO" snapshot. Without coalesce the second RX-burst
    /// would only start 50 ms later and, on rapid tuning, land on a newer VFO,
    /// causing RX1 and RX2 DDC-centers to end up on different freqs.
    async fn execute_recenter_rx1(&mut self) {
        let coupled = self.vfo_sync_on;
        let flag_until = Instant::now() + std::time::Duration::from_millis(200);
        self.ctun_recenter.rx1.recentering = true;
        self.ctun_recenter.rx1.flag_clear_at = Some(flag_until);
        if coupled {
            self.ctun_recenter.rx2.recentering = true;
            self.ctun_recenter.rx2.flag_clear_at = Some(flag_until);
        }
        debug!(
            "TCI: ctun recenter rx=0 START vfo={} coupled={}",
            self.vfo_a_freq, coupled
        );
        self.send_ctun(0, false).await;
        if coupled {
            self.send_ctun(1, false).await;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        self.send_ctun(0, true).await;
        if coupled {
            self.send_ctun(1, true).await;
        }
        // Optimistic DDS-cache update: after ZZCx1 Thetis has forced
        // DDC center = current VFO. Don't wait for the upstream `dds:` push -
        // that adds 100-1000 ms of stale spectrum on the client. If Thetis
        // later pushes a different value (rare, rounding), the equality check
        // in the Dds notification handler covers it.
        self.dds_freq[0] = self.vfo_a_freq;
        if coupled && self.ctun_route(1).can_recenter() {
            self.dds_freq[1] = self.vfo_b_freq;
        }
        debug!("TCI: ctun recenter rx=0 END coupled={}", coupled);
    }

    /// Recenter-burst RX2: ZZCO0 -> 50ms -> ZZCO1.
    /// **Important:** RX2-CTUN uses **ZZCO**, not ZZCP. ZZCP = compander
    /// (audio); ZZCO = CTUN RX2.
    ///
    /// **VFO sync coalesce:** symmetric to `execute_recenter_rx1` - when
    /// VFO sync is ON this burst also does the RX1-CTUN-toggle interleaved.
    /// See the comment there for the motivation.
    async fn execute_recenter_rx2(&mut self) {
        let coupled = self.vfo_sync_on;
        let flag_until = Instant::now() + std::time::Duration::from_millis(200);
        self.ctun_recenter.rx2.recentering = true;
        self.ctun_recenter.rx2.flag_clear_at = Some(flag_until);
        if coupled {
            self.ctun_recenter.rx1.recentering = true;
            self.ctun_recenter.rx1.flag_clear_at = Some(flag_until);
        }
        debug!(
            "TCI: ctun recenter rx=1 START vfo={} coupled={}",
            self.vfo_b_freq, coupled
        );
        self.send_ctun(1, false).await;
        if coupled {
            self.send_ctun(0, false).await;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        self.send_ctun(1, true).await;
        if coupled {
            self.send_ctun(0, true).await;
        }
        debug!("TCI: ctun recenter rx=1 END coupled={}", coupled);
    }

    /// Band-switch heuristic: VFO-jump > DDC-bandwidth -> operator has done a
    /// band-switch. Force CTUN-ON again (Thetis can remember CTUN-state per band).
    /// Called from network.rs after vfo-event-update.
    pub async fn detect_band_switch_and_reforce(&mut self) {
        if !self.ctun_route(0).can_recenter() && !self.ctun_route(1).can_recenter() {
            self.prev_vfo_a_for_ctun = self.vfo_a_freq;
            self.prev_vfo_b_for_ctun = self.vfo_b_freq;
            return;
        }
        let bw_rx1 = self.ddc_sample_rate_rx1 as u64;
        let bw_rx2 = self.ddc_sample_rate_rx2 as u64;
        let jump_a = (self.vfo_a_freq as i128 - self.prev_vfo_a_for_ctun as i128).unsigned_abs() as u64;
        let jump_b = (self.vfo_b_freq as i128 - self.prev_vfo_b_for_ctun as i128).unsigned_abs() as u64;
        let band_switch = (bw_rx1 > 0 && jump_a > bw_rx1 && self.prev_vfo_a_for_ctun > 0)
            || (bw_rx2 > 0 && jump_b > bw_rx2 && self.prev_vfo_b_for_ctun > 0);
        if band_switch {
            debug!(
                "TCI: ctun band-switch detected (vfo_a jump={} > bw_rx1={} OR vfo_b jump={} > bw_rx2={}); forcing CTUN on again",
                jump_a, bw_rx1, jump_b, bw_rx2
            );
            self.force_ctun_on_if_capable().await;
        }
        self.prev_vfo_a_for_ctun = self.vfo_a_freq;
        self.prev_vfo_b_for_ctun = self.vfo_b_freq;
    }

    /// The rate in the header of an IQ message of RX2. hpsdr-rs runs its extra receiver at a rate
    /// of its own and says it only there (its `iq_samplerate` is receiver 0's), so with hpsdr-rs
    /// this is RX2's rate. Thetis says RX2's rate in TCI itself (`iq_samplerate`, the fork's
    /// `ddc_sample_rate_ex`), and that stays.
    pub(crate) fn note_rx2_iq_rate(&mut self, rate: u32) {
        if rate == 0 || !self.sdr_identity.is_hpsdr_rs() || rate == self.ddc_sample_rate_rx2 {
            return;
        }
        info!("TCI: hpsdr-rs RX2 rate {} Hz from its IQ (was {} Hz)", rate, self.ddc_sample_rate_rx2);
        self.ddc_sample_rate_rx2 = rate;
    }

    /// Is anything on the air that holds the automatic recenter: our own PTT,
    /// Thetis's TRX (a footswitch, VOX, its own button), or Tune - a carrier
    /// too. One place for the three checks that
    /// spelled it out, without Tune.
    pub fn transmitting_for_ctun(&self) -> bool {
        self.tx_active || self.thetis_on_the_air()
    }

    /// Both reasons apart, for the PA rule, which keeps them apart on purpose
    /// (`pa_policy::TxSources`, build 272). The fields are private (build
    /// 276): "on the air" is `thetis_on_the_air`, nowhere else.
    pub fn thetis_trx_and_tune(&self) -> (bool, bool) {
        (self.thetis_tx_active, self.tune_active)
    }

    /// Our own Tune on `receiver`, through the same merge as Thetis's
    /// notification, so a TUNE OFF for receiver 0 does not push receiver 1
    /// aside. Called from `send`, for every TUNE that goes out.
    pub(crate) fn tune_from_us(&mut self, receiver: usize, on: bool) {
        let ours = merge_tune(&mut self.tune_ours, receiver, on);
        let any = ours || self.tune_rx.iter().any(|&r| r);
        self.set_tune_active(any);
    }

    /// The receivers with a TUNE on, ours or reported: what the RX-only stop
    /// switches off.
    fn tune_any_side(&self) -> [bool; 2] {
        [self.tune_rx[0] || self.tune_ours[0], self.tune_rx[1] || self.tune_ours[1]]
    }

    /// Set what Thetis reports, for a test outside this file.
    #[cfg(test)]
    pub(crate) fn set_on_the_air_for_test(&mut self, trx: bool, tune: bool) {
        self.thetis_tx_active = trx;
        self.tune_active = tune;
    }

    /// A command as `send` records it in our TUNE intent, for a test outside
    /// this file (the link itself is not needed for what is recorded).
    #[cfg(test)]
    pub(crate) fn tune_sent_for_test(&mut self, cmd: &str) {
        self.we_tune.sent(cmd);
    }

    /// The two flags `send` reads, for a test outside this file: the very
    /// ones the controller holds, not copies.
    #[cfg(test)]
    pub(crate) fn gate_handles_for_test(&self) -> (Arc<AtomicBool>, Arc<AtomicBool>) {
        (self.tx_blocked.clone(), self.rx_only_position.clone())
    }

    /// The link drops as the reader sees it, for a test outside this file.
    #[cfg(test)]
    pub(crate) fn disconnect_for_test(&mut self) {
        self.handle_disconnect();
    }

    /// Thetis is putting out a carrier: its TRX notification (MOX, a
    /// footswitch, VOX, ThetisLink) or Tune. The one definition (build 275):
    /// `PttController::tx_now` and `transmitting_for_ctun` ask it.
    pub fn thetis_on_the_air(&self) -> bool {
        self.thetis_tx_active || self.tune_active
    }

    /// PTT-off transition detection: trigger forces eval.
    /// Detect `transmitting_for_ctun` (ours, Thetis's TRX, or Tune) to also let
    /// external-PTT-off (footswitch, VOX, Thetis manual TX) and the end of Tune
    /// through.
    /// Returns true if PTT-off detection just occurred.
    pub fn detect_ptt_off_transition(&mut self) -> bool {
        let any_tx_now = self.transmitting_for_ctun();
        let was_tx = self.prev_tx_active_for_ctun;
        self.prev_tx_active_for_ctun = any_tx_now;
        was_tx && !any_tx_now
    }

    /// Process a single TCI notification
    async fn handle_notification(&mut self, notif: TciNotification) {
        match notif {
            TciNotification::TciCapsEx { caps } => {
                let had_caps = !self.server_caps.is_empty();
                let had_queue_report = self.has_cap("tx_queue_report_ex");
                self.server_caps = caps.into_iter().collect();
                if !had_queue_report && self.has_cap("tx_queue_report_ex") {
                    info!("TCI: Thetis reports its TX queue per over (tx_queue_report_ex)");
                }
                let has_caps = !self.server_caps.is_empty();
                info!("TCI: server caps = {:?}", self.server_caps);
                // Caps dropped to empty (extensions toggled OFF in Thetis mid-
                // session): reset state-machines that piggy-back on the cap
                // surface so the next toggle ON starts clean.
                if had_caps && !has_caps {
                    info!("TCI: ThetisLink extensions disabled; releasing _ex feature surface");
                    self.ctun_recenter.fork_active_logged = false;
                    // Without the fork pushing s9_frequency_ex we have no
                    // way to know the user's setting, so fall back to the
                    // IARU Region 1 convention (S9 = -93 dBm above 50 MHz).
                    self.s9_frequency_hz = 50_000_000;
                }
                // Claim auto-recenter ownership when caps transition from
                // empty -> non-empty (initial connect, or toggle ON after a
                // previous OFF). Skipping when caps were already populated
                // avoids re-spamming a claim on every refresh frame.
                if !had_caps && has_caps && self.has_cap("auto_recenter_owner_ex") {
                    info!("TCI: claiming auto-recenter ownership");
                    self.send("auto_recenter_owner_ex:true;").await;
                }
            }
            TciNotification::Identity(line) => {
                let was_hpsdr_rs = self.sdr_identity.is_hpsdr_rs();
                self.sdr_identity.apply(line);
                info!("TCI: radio software: {}", self.sdr_identity.line());
                if let Some(lead) = &self.tx_lead {
                    lead.store(tx_lead_samples(self.sdr_identity.is_hpsdr_rs()), Ordering::Relaxed);
                }
                if !was_hpsdr_rs && self.sdr_identity.is_hpsdr_rs() {
                    info!("TCI: hpsdr-rs: RX2 is its extra receiver (vfo:1,0), not VFO B (vfo:0,1)");
                    // Its state dump at connect gave vfo:0,1 before app_ex, and
                    // that was the main receiver's VFO B; ask for RX2's own.
                    self.send("VFO:1,0;").await;
                    // It says who it is after READY, so CTUN is put on here and not there.
                    info!("TCI: hpsdr-rs: ThetisLink keeps CTUN on for RX2 and recentres it over rx_ctun_ex (RX1: hpsdr-rs takes no rx_ctun_ex for receiver 0)");
                    self.force_ctun_on_if_capable().await;
                }
            }
            TciNotification::Ready => {
                info!("TCI: READY received, sending init commands");
                self.power_on = true;
                self.send_init_commands().await;
                // A WAV playback that ended while TCI was down (build 224). With
                // a question still waiting, the state stays for its answer too
                // (build 225): Thetis may answer with our own ZZET0.
                let due = if self.txeq_bypass_pending {
                    self.txeq_restore_due
                } else {
                    self.txeq_restore_due.take()
                };
                if let Some(cmd) = txeq_bypass_restore(due) {
                    self.txeq_restore_sent = self.txeq_restore_due.is_some();
                    self.run_cat(cmd).await;
                    info!(
                        "Thetis TXEQ bypass: restored to {} at the new TCI connection",
                        if cmd == "ZZET1" { "on" } else { "off" }
                    );
                }
                // TL2-1 ctun-auto-recenter: force CTUN-ON at init when cap is present.
                // Idempotent - not harmful to run even when cap is absent.
                self.force_ctun_on_if_capable().await;
            }
            TciNotification::Vfo { receiver, channel, freq } => {
                match (receiver, channel) {
                    (0, 0) => {
                        if freq != self.vfo_a_freq {
                            log::debug!("TCI VFO A: {} Hz", freq);
                            self.vfo_a_freq = freq;
                            // VFO-sync optimistic mirror: when Thetis has VFO sync ON,
                            // the matching `vfo:0,1` push for the sync'd RX may arrive
                            // 100-1000 ms later than `vfo:0,0`. Mirror immediately so
                            // the periodic broadcast (10 Hz) sends both VFOs to the
                            // client at the same tick - avoids "synced VFO marker lags
                            // behind active VFO marker on the client". When Thetis's
                            // delayed push eventually arrives with the same value the
                            // equality check below silently absorbs it.
                            if self.vfo_sync_on && freq != self.vfo_b_freq {
                                log::debug!("TCI VFO A->B mirror (sync ON): {} Hz", freq);
                                self.vfo_b_freq = freq;
                            }
                            // TL2-1 ctun-auto-recenter: on a VFO-event first ensure
                            // CTUN-on; then band-switch
                            // detect and trigger-eval. This solves the edge-case where the
                            // operator clicks CTUN-off and then starts tuning - the feature keeps
                            // working without the operator needing to touch the disable checkbox.
                            self.ensure_ctun_on_for_rx(0).await;
                            self.detect_band_switch_and_reforce().await;
                            let z = self.effective_zoom_rx1_cache;
                            self.trigger_eval_and_act_rx1(z).await;
                        }
                    }
                    // hpsdr-rs: receiver 0 channel 1 is its main receiver's
                    // VFO B, not RX2 (SdrIdentity::rx2_vfo).
                    (0, 1) if self.sdr_identity.is_hpsdr_rs() => {}
                    (0, 1) | (1, 0) => {
                        if freq != self.vfo_b_freq {
                            log::debug!("TCI VFO B: {} Hz", freq);
                            self.vfo_b_freq = freq;
                            // VFO-sync optimistic mirror, symmetric to the VFO-A path.
                            if self.vfo_sync_on && freq != self.vfo_a_freq {
                                log::debug!("TCI VFO B->A mirror (sync ON): {} Hz", freq);
                                self.vfo_a_freq = freq;
                            }
                            // Same for RX2: ensure CTUN on, then band-switch + trigger-eval.
                            self.ensure_ctun_on_for_rx(1).await;
                            self.detect_band_switch_and_reforce().await;
                            let z = self.effective_zoom_rx2_cache;
                            self.trigger_eval_and_act_rx2(z).await;
                        }
                    }
                    _ => {}
                }
            }
            TciNotification::Dds { receiver, freq } => {
                let idx = (receiver as usize).min(1);
                if freq != self.dds_freq[idx] {
                    log::debug!("TCI DDS[{}]: {} Hz", receiver, freq);
                    self.dds_freq[idx] = freq;
                }
            }
            TciNotification::Modulation { receiver, mode_str } => {
                let mode = mode_str_to_u8(&mode_str);
                match receiver {
                    0 => {
                        if mode != self.vfo_a_mode {
                            info!("TCI mode A: {} ({})", mode_str, mode);
                            self.vfo_a_mode = mode;
                        }
                    }
                    1 => {
                        if mode != self.vfo_b_mode {
                            info!("TCI mode B: {} ({})", mode_str, mode);
                            self.vfo_b_mode = mode;
                        }
                    }
                    _ => {}
                }
            }
            TciNotification::Trx { receiver, active } => {
                // A PTT left behind (build 213): Thetis keeps a TCI client's PTT
                // when that client's connection goes away (stock Thetis; the fork
                // clears it since TL2-6), so after a server restart Thetis can
                // still be transmitting for nobody. Answered on the receiver it
                // names: `TRX:0` would move a VFO-B transmitter to VFO A.
                // TUNE keys MOX too: our own TUNE is ours, not a PTT left behind.
                // Read before `left_behind` marks the receiver seen.
                let snapshot = !self.first_trx.seen(receiver);
                if self.first_trx.left_behind(receiver, active, self.tx_active || self.we_tune.on()) {
                    warn!(
                        "SAFETY: Thetis was transmitting on receiver {} when the server connected and nothing here holds the PTT; TRX:{},false sent",
                        receiver, receiver
                    );
                    self.send(&format!("TRX:{},false;", receiver)).await;
                    // A send the writer could not take ended the connection
                    // there, and with it what this one knew of Thetis: what it
                    // reported is not written back over that.
                    if !self.connected {
                        return;
                    }
                }
                // RX-only Amplitec gate: server-initiated PTT paths are already
                // preventively closed off in `PttController`, but Thetis's own
                // PTT (spacebar, footswitch, hardware-PTT on the radio)
                // reaches Thetis without the server seeing it coming. Here
                // we catch the incoming TRX-notif and send
                // `TRX:0,false;` straight back - sub-100 ms reaction time compared
                // to the ~200 ms broadcast-tick check.
                let blocked = self.rx_only_position.load(Ordering::Relaxed);
                debug!("TCI TRX recv: active={} rx_only_position={}", active, blocked);
                // Kept before the RX-only answer: a TUNE on a position that is
                // already RX-only is stopped from the loop on this receiver.
                if active {
                    self.thetis_tx_receiver = receiver;
                }
                // TL2-1 ctun-auto-recenter: mirror TRX-state in separate
                // `thetis_tx_active` so external-PTT (Thetis-self, footswitch,
                // VOX, etc.) also causes ctun-recenter defer. Per receiver, as
                // TUNE: the off of the connect snapshot is the other receiver
                // (`trx:0,true` then `trx:1,false`) and wipes nothing; a later off
                // is off (one MOX). Recorded also on an RX-only position, so a
                // switch that waits for the block sees this carrier.
                if active {
                    self.thetis_trx_rx[(receiver as usize).min(1)] = true;
                } else if snapshot {
                    self.thetis_trx_rx[(receiver as usize).min(1)] = false;
                } else {
                    self.thetis_trx_rx = [false; 2];
                }
                self.thetis_tx_active = self.thetis_trx_rx.iter().any(|&t| t);
                if active && blocked {
                    warn!("Thetis-direct TX detected on RX-only Amplitec position; forcing TRX off (receiver {})", receiver);
                    // On the receiver it names, as for a PTT left behind (build 214):
                    // `TRX:0` would move a VFO-B transmitter to VFO A. Thetis
                    // reports the off after it, which clears the flag again.
                    self.send(&format!("TRX:{},false;", receiver)).await;
                    return;
                }
                if let Some(state) = self.trx_line.note(self.thetis_tx_active, self.tx_active) {
                    info!("TCI TRX: {}", state);
                }
            }
            TciNotification::Drive { receiver: _, value } => {
                if value != self.drive_level {
                    log::debug!("TCI Drive: {}%", value);
                    self.drive_level = value;
                }
            }
            TciNotification::RxFilterBand { receiver, low, high } => {
                match receiver {
                    0 => {
                        if low != self.filter_low_hz || high != self.filter_high_hz {
                            self.filter_low_hz = low;
                            self.filter_high_hz = high;
                        }
                    }
                    1 => {
                        if low != self.filter_rx2_low_hz || high != self.filter_rx2_high_hz {
                            self.filter_rx2_low_hz = low;
                            self.filter_rx2_high_hz = high;
                        }
                    }
                    _ => {}
                }
            }
            TciNotification::S9FrequencyEx { mhz } => {
                let new_hz = (mhz * 1_000_000.0).round() as u64;
                if new_hz != self.s9_frequency_hz {
                    info!("TCI: S9 frequency threshold = {:.3} MHz (was {:.3} MHz)",
                          mhz, self.s9_frequency_hz as f64 / 1_000_000.0);
                    self.s9_frequency_hz = new_hz;
                }
            }
            TciNotification::RxChannelSensors { receiver, channel: _, dbm, dbm_sig, dbm_peakbin } => {
                let now = Instant::now();
                let use_ = sensor_use(dbm_sig.is_some(), self.sensors_ex_at, now);
                if matches!(use_, SensorUse::Extended { .. }) {
                    if use_ == (SensorUse::Extended { newly: true }) {
                        info!("TCI: rx_channel_sensors_ex active (all 3 sources cached)");
                    }
                    self.sensors_ex_at = Some(now);
                    // _ex format: Thetis provides all three sources per tick
                    // (Sig=peak-hold, Avg=true-mean, MaxBin=peak FFT bin) so
                    // each client can subscribe via SmeterSources. Cache all
                    // three; the broadcast loop in network.rs picks the right
                    // one per client.
                    let idx = (receiver as usize).min(1);
                    self.smeter_raw_dbm[idx] = Some(dbm);
                    if receiver == 0 {
                        self.smeter_direct_dbm = Some(dbm);
                        self.smeter_sig_dbm = dbm_sig;
                        self.smeter_peakbin_dbm = dbm_peakbin;
                    } else {
                        self.smeter_rx2_direct_dbm = Some(dbm);
                        self.smeter_rx2_sig_dbm = dbm_sig;
                        self.smeter_rx2_peakbin_dbm = dbm_peakbin;
                    }
                } else if use_ == SensorUse::IgnorePlain {
                    // The _ex format is current: the plain one alongside it is
                    // ignored, its instant values would override the average.
                } else {
                    if use_ == SensorUse::PlainAfterExtendedStopped {
                        self.sensors_ex_at = None;
                        // The _ex format stopped (the extensions switched off,
                        // or another Thetis): its last values must not stand
                        // in for the meter, the getters prefer them.
                        info!("TCI: rx_channel_sensors_ex stopped; back to the plain sensor messages");
                        self.forget_sensor_values();
                    }
                    // Legacy format: do our own RMS averaging
                    let mw = 10.0_f32.powf(dbm / 10.0);
                    let window = if receiver == 0 { &mut self.smeter_window } else { &mut self.smeter_rx2_window };
                    if window.len() >= 4 {
                        window.pop_front();
                    }
                    window.push_back(mw);
                }
                if receiver == 0 && use_ != SensorUse::IgnorePlain {
                    if let Some(line) = self.after_over.as_mut().and_then(|a| a.take(dbm, dbm_sig, Instant::now())) {
                        info!("{line}");
                        self.after_over = None;
                    }
                }
            }
            TciNotification::TxSensors { _receiver: _, _mic_dbm: _, power_w, _peak_w: _, swr } => {
                self.fwd_power.take(power_w.clamp(0.0, 200.0), Instant::now());
                if power_w >= 0.5 && self.tune_unsaid.take().is_some() {
                    info!("TCI: first power of this Tune {:.1} W, SWR {:.2}", power_w, swr);
                }
                self.swr = swr;
            }
            TciNotification::Start => {
                info!("TCI: START");
                self.power_on = true;
            }
            TciNotification::Stop => {
                info!("TCI: STOP");
                self.power_on = false;
            }
            TciNotification::Volume { .. } => {
                // Master volume - not used for RX AF gain sync
            }
            TciNotification::RxVolume { receiver, _sub_rx: 0, db } => {
                let pct = volume_from_db(db);
                if receiver == 0 {
                    self.rx_af_gain = pct;
                } else if receiver == 1 {
                    self.rx2_af_gain = pct;
                }
                if let Some(trail) = self.volume_trail.get_mut(receiver as usize) {
                    trail.reported(db, pct, Instant::now());
                }
                debug!("TCI: RX{} volume = {:.1} dB ({}%)", receiver + 1, db, pct);
            }
            // Channel 1 is the sub receiver's own AF slider, which Thetis keeps
            // apart from the main one (and for RX2 repeats channel 0): not this
            // receiver's volume.
            TciNotification::RxVolume { .. } => {}
            TciNotification::DiversityAutonullProgress { round, total, phase, gain_db, smeter } => {
                debug!("TCI: Auto-null progress {}/{}: phase={:.1}° gain={:.1}dB smeter={:.1}dBm", round, total, phase, gain_db, smeter);
                self.diversity_auto_progress = Some((round, total, phase, gain_db, smeter));
                // Update phase from progress; gain is updated via diversity_gain_ex push
                self.diversity_phase = (phase * 100.0) as i32;
            }
            TciNotification::DiversityAutonullDone { phase, gain_db, improvement_db } => {
                info!("TCI: Auto-null done: phase={:.1}° gain={:.1}dB improvement={:.1}dB", phase, gain_db, improvement_db);
                self.diversity_auto_done = Some((phase, gain_db, improvement_db));
            }
            TciNotification::DiversityAutonullError { message } => {
                warn!("TCI: Auto-null error: {}", message);
            }
            TciNotification::DiversitySweepResult { sweep_type, results } => {
                let min = results.iter().min_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal));
                if let Some((best_val, best_dbm)) = min {
                    info!("TCI: Diversity sweep {}: {} points, best={:.1} at {:.1}dBm",
                        sweep_type, results.len(), best_val, best_dbm);
                }
                self.diversity_sweep_result = Some((sweep_type, results));
            }
            TciNotification::AgcAutoEx { receiver, enabled } => {
                if receiver == 0 { self.agc_auto_rx1 = enabled; }
                else { self.agc_auto_rx2 = enabled; }
                debug!("TCI: RX{} AGC Auto = {}", receiver + 1, enabled);
            }
            TciNotification::RxAnfEnable { receiver, enabled } => {
                if receiver == 0 { self.anf_on = enabled; }
                else { self.rx2_anf_on = enabled; }
                debug!("TCI: RX{} ANF = {}", receiver + 1, enabled);
            }
            TciNotification::RxNrEnable { receiver, enabled, level } => {
                let held = if receiver == 0 { &mut self.nr_level } else { &mut self.rx2_nr_level };
                let nr = step_said("NR", receiver, *held, enabled, level);
                *held = nr;
                debug!("TCI: RX{} NR = {} (level {})", receiver + 1, enabled, nr);
            }
            TciNotification::TxChrono { .. } => {
                // Handled directly in reader task for low latency
            }
            // RX2's own address: Thetis's VFO B, hpsdr-rs's extra receiver,
            // which says rx_channel_enable:1,0,true when it opens.
            TciNotification::RxChannelEnable { receiver, channel, enabled }
                if (receiver, channel) == self.sdr_identity.rx2_vfo() =>
            {
                info!("TCI: RX2 (rx_channel_enable:{},{}) {}", receiver, channel,
                    if enabled { "enabled" } else { "disabled" });
                if enabled && self.audio_started {
                    // (Re)start audio and IQ for RX2 when it gets enabled
                    self.send("AUDIO_START:1;").await;
                    self.send("IQ_START:1;").await;
                }
            }
            TciNotification::RxChannelEnable { .. } => {}
            TciNotification::MonEnable { enabled } => {
                if enabled != self.mon_on {
                    debug!("TCI: MON {}", if enabled { "ON" } else { "OFF" });
                    self.mon_on = enabled;
                }
            }
            TciNotification::AgcMode { receiver: 0, mode } => { self.agc_mode = mode; }
            TciNotification::AgcMode { receiver: 1, mode } => { self.rx2_agc_mode = mode; }
            TciNotification::AgcMode { .. } => {}
            TciNotification::AgcGain { receiver: 0, gain } => { self.agc_gain = agc_gain_in_range(gain); }
            TciNotification::AgcGain { receiver: 1, gain } => { self.rx2_agc_gain = agc_gain_in_range(gain); }
            TciNotification::AgcGain { .. } => {}
            TciNotification::RitEnable { receiver: 0, enabled } => { self.rit_enable = enabled; }
            TciNotification::RitEnable { .. } => {}
            TciNotification::RitOffset { receiver: 0, offset } => { self.rit_offset = offset; }
            TciNotification::RitOffset { .. } => {}
            TciNotification::XitEnable { receiver: 0, enabled } => { self.xit_enable = enabled; }
            TciNotification::XitEnable { .. } => {}
            TciNotification::XitOffset { receiver: 0, offset } => { self.xit_offset = offset; }
            TciNotification::XitOffset { .. } => {}
            TciNotification::SqlEnable { receiver: 0, enabled } => { self.sql_enable = enabled; }
            TciNotification::SqlEnable { receiver: 1, enabled } => { self.rx2_sql_enable = enabled; }
            TciNotification::SqlEnable { .. } => {}
            TciNotification::SqlLevel { receiver: 0, level } => { self.sql_level = sql_level_from_db(level); }
            TciNotification::SqlLevel { receiver: 1, level } => { self.rx2_sql_level = sql_level_from_db(level); }
            TciNotification::SqlLevel { .. } => {}
            TciNotification::NbEnable { receiver: 0, enabled, level } => {
                // Symmetric with the RxNrEnable handler: force level=0 when enabled=false.
                // Thetis sometimes sends the last level back with enabled=false; without this
                // guard the client-side `nb_level` stays stuck at e.g. 2 -> the NB-button does not cycle
                // back to "off".
                self.nb_enable = enabled;
                self.nb_level = step_said("NB", 0, self.nb_level, enabled, level);
            }
            TciNotification::NbEnable { receiver: 1, enabled, level } => {
                self.rx2_nb_level = step_said("NB", 1, self.rx2_nb_level, enabled, level);
            }
            TciNotification::NbEnable { .. } => {}
            TciNotification::CwKeyerSpeed { speed } => { self.cw_keyer_speed = speed; }
            TciNotification::VfoLock { enabled } => {
                debug!("TCI notify: vfo_lock A = {}", enabled);
                self.vfo_lock = enabled;
            }
            TciNotification::VfoLockB { enabled } => {
                debug!("TCI notify: vfo_lock B = {}", enabled);
                self.rx2_vfo_lock = enabled;
            }
            TciNotification::BinEnable { receiver: 0, enabled } => { self.binaural = enabled; }
            TciNotification::BinEnable { receiver: 1, enabled } => { self.rx2_binaural = enabled; }
            TciNotification::BinEnable { .. } => {}
            TciNotification::ApfEnable { receiver: 0, enabled } => {
                debug!("TCI notify: apf_enable rx1 = {}", enabled);
                self.apf_enable = enabled;
            }
            TciNotification::ApfEnable { receiver: 1, enabled } => {
                debug!("TCI notify: apf_enable rx2 = {}", enabled);
                self.rx2_apf_enable = enabled;
            }
            TciNotification::ApfEnable { .. } => {}
            TciNotification::Mute { enabled } => {
                debug!("TCI notify: mute = {}", enabled);
                self.mute = enabled;
            }
            TciNotification::RxMute { receiver: 0, enabled } => {
                debug!("TCI notify: rx_mute rx1 = {}", enabled);
                self.rx_mute = enabled;
            }
            TciNotification::RxMute { .. } => {}
            TciNotification::NfEnable { receiver: 0, enabled } => {
                debug!("TCI notify: nf_enable rx1 = {}", enabled);
                self.nf_enable = enabled;
            }
            TciNotification::NfEnable { receiver: 1, enabled } => {
                debug!("TCI notify: nf_enable rx2 = {}", enabled);
                self.rx2_nf_enable = enabled;
            }
            TciNotification::NfEnable { .. } => {}
            TciNotification::RxBalance { receiver: 0, channel: 0, value } => {
                debug!("TCI notify: rx_balance = {}", value);
                self.rx_balance = value.clamp(-40, 40) as i8;
            }
            TciNotification::RxBalance { .. } => {}
            TciNotification::Tune { receiver, active } if receiver < 2 => {
                // A tune carrier left behind (build 214): Thetis keeps a TCI
                // client's TUNE when its connection goes away (stock; the fork
                // clears it since TL2-7).
                // Read before `tune_report` marks the receiver seen.
                let snapshot = !self.first_tune.seen(receiver);
                if tune_report(&mut self.first_tune, &mut self.we_tune, receiver, active) {
                    warn!(
                        "SAFETY: Thetis was tuning on receiver {} when the server connected and nothing here asked for it; tune:{},false sent",
                        receiver, receiver
                    );
                    self.send(&format!("tune:{},false;", receiver)).await;
                    // As in the TRX arm: a send that ended the connection
                    // leaves nothing of this report to keep.
                    if !self.connected {
                        return;
                    }
                }
                let mut reported = merge_tune(&mut self.tune_rx, receiver as usize, active);
                if !active && !snapshot {
                    // Thetis has one TUN and names a receiver per report (VFO B
                    // with RX2 on can move it between the on and the off): an
                    // off on either is off, for what it reported and what we asked.
                    // Not the first report on its receiver: at connect Thetis
                    // reports both, `tune:0,true` then `tune:1,false` with a TUNE
                    // on VFO A, and that off is the other receiver of the same
                    // snapshot (`tune_report` keeps `we_tune` the same way).
                    self.tune_rx = [false; 2];
                    self.tune_ours = [false; 2];
                    reported = false;
                }
                let any = reported || self.tune_ours.iter().any(|&o| o);
                if any != self.tune_active {
                    debug!("TCI: TUNE {} (rx{})", if any { "ON" } else { "OFF" }, receiver);
                    self.set_tune_active(any);
                }
            }
            TciNotification::Tune { .. } => {}
            TciNotification::TuneDrive { receiver: 0, power } => {
                if power != self.tune_drive {
                    debug!("TCI: Tune drive = {}%", power);
                    self.tune_drive = power;
                }
            }
            TciNotification::TuneDrive { .. } => {}
            TciNotification::MonVolume { db } => {
                if db != self.mon_volume {
                    debug!("TCI: Mon volume = {} dB", db);
                    self.mon_volume = db;
                }
            }
            TciNotification::CalibrationEx { receiver, meter_cal, xvtr_gain, six_m_gain } => {
                let idx = (receiver as usize).min(1);
                let changed = (meter_cal - self.meter_cal_offset[idx]).abs() > 0.01
                    || (xvtr_gain - self.xvtr_gain_offset[idx]).abs() > 0.01
                    || (six_m_gain - self.six_m_gain_offset[idx]).abs() > 0.01;
                if changed {
                    debug!("TCI: calibration_ex rx{} meter_cal={:.2} xvtr={:.1} 6m={:.1}",
                        receiver, meter_cal, xvtr_gain, six_m_gain);
                    self.meter_cal_offset[idx] = meter_cal;
                    self.xvtr_gain_offset[idx] = xvtr_gain;
                    self.six_m_gain_offset[idx] = six_m_gain;
                }
            }
            TciNotification::TxProfilesEx { names } => {
                // Thetis sends the list on connect and again after START, so the
                // same ten names went into the log twice per session. Only a list
                // that actually differs is news.
                if self.tx_profile_names != names {
                    info!("TCI: TX profiles: {:?}", names);
                } else {
                    log::debug!("TCI: TX profiles unchanged ({} entries)", names.len());
                }
                self.tx_profile_names = names;
                // Recalculate active index if we already have a profile name
                if !self.tx_profile_name.is_empty() {
                    let idx = self.tx_profile_names.iter()
                        .position(|n| n == &self.tx_profile_name)
                        .unwrap_or(0) as u8;
                    self.tx_profile = idx;
                    debug!("TCI: TX profile index recalculated: \"{}\" = {}", self.tx_profile_name, idx);
                }
            }
            TciNotification::TxProfileEx { name } => {
                if name != self.tx_profile_name {
                    let idx = self.tx_profile_names.iter()
                        .position(|n| n == &name)
                        .unwrap_or(0) as u8;
                    info!("TCI: TX profile = \"{}\" (index {})", name, idx);
                    self.tx_profile_name = name;
                    self.tx_profile = idx;
                }
            }
            // ── ThetisLink extended controls (state tracking) ─────────────
            TciNotification::CtunEx { receiver, enabled } => {
                // Per-RX cache update - used by ctun-auto-recenter to check on a VFO-event
                // whether CTUN is ON, and if not to force it first.
                let changed = match receiver {
                    0 => { let p = self.ctun; self.ctun = enabled; p != enabled }
                    1 => { let p = self.ctun_rx2; self.ctun_rx2 = enabled; p != enabled }
                    _ => false,
                };
                if changed {
                    info!("TCI: CTUN RX{} = {}", receiver + 1, enabled);
                } else {
                    log::debug!("TCI: CTUN RX{} = {} (unchanged)", receiver + 1, enabled);
                }
            }
            TciNotification::VfoSyncEx { enabled } => {
                if self.vfo_sync_on != enabled {
                    self.vfo_sync_on = enabled;
                    info!("TCI: VFO sync = {}", enabled);
                } else {
                    log::debug!("TCI: VFO sync = {} (unchanged)", enabled);
                }
            }
            TciNotification::FmDeviationEx { receiver, hz } => {
                self.fm_deviation = if hz >= 5000 { 1 } else { 0 };
                log::debug!("TCI: FM deviation RX{} = {} Hz", receiver + 1, hz);
            }
            // Stock v2.10.3.14+: iq_samplerate is the global IQ stream / DDC sample rate (Hz).
            // Primary source for DDC rate state. Both RX1 and RX2 receive the same value
            // because stock TCI exposes one global rate (DDC protocol 2 hardware does support
            // per-RX rates - that needs a fork extension).
            TciNotification::IqSamplerate { rate } => {
                // Defensive: stock .14/.15 never sends rate=0, but future-Thetis
                // builds or a corrupt push could set state to 0 and the client-UI
                // (`if rate > 0`) would hide the DDC-rate-button. Skip 0.
                if rate == 0 {
                    log::debug!("TCI: iq_samplerate = 0 Hz, skipped (preserving last known rate)");
                    return;
                }
                // hpsdr-rs's is receiver 0's; its extra receiver says its own in its IQ
                // (`note_rx2_iq_rate`), and until it has, RX2 takes this one.
                let rx2_too = !self.sdr_identity.is_hpsdr_rs() || self.ddc_sample_rate_rx2 == 0;
                if self.ddc_sample_rate_rx1 != rate || (rx2_too && self.ddc_sample_rate_rx2 != rate) {
                    info!("TCI: iq_samplerate = {} Hz{}", rate, if rx2_too { "" } else { " (RX1)" });
                }
                self.ddc_sample_rate_rx1 = rate;
                if rx2_too {
                    self.ddc_sample_rate_rx2 = rate;
                }
            }
            // Stock v2.10.3.14+: if_limits gives the IF range; sample rate ≈ high - low.
            // Used as FALLBACK only - applied when iq_samplerate has not yet populated state.
            TciNotification::IfLimits { low, high } => {
                let derived = high.saturating_sub(low).max(0) as u32;
                if self.ddc_sample_rate_rx1 == 0 && derived > 0 {
                    info!("TCI: if_limits fallback -> ddc_sample_rate = {} Hz (low={}, high={})",
                        derived, low, high);
                    self.ddc_sample_rate_rx1 = derived;
                    self.ddc_sample_rate_rx2 = derived;
                } else {
                    log::debug!("TCI: if_limits = {} .. {} Hz (iq_samplerate already set)", low, high);
                }
            }
            TciNotification::RxStepAttEx { receiver, db } => {
                let db = db as i32;
                if receiver == 0 { self.step_att_rx1 = db; }
                else { self.step_att_rx2 = db; }
                debug!("TCI: rx_step_att_ex RX{} = {} dB", receiver + 1, db);
            }
            TciNotification::RxStepAttEnabledEx { receiver, enabled } => {
                if receiver == 0 { self.step_att_enabled_rx1 = enabled; }
                else { self.step_att_enabled_rx2 = enabled; }
                debug!("TCI: rx_step_att_enabled_ex RX{} = {}", receiver + 1, enabled);
            }
            TciNotification::RxPreampAttEx { receiver, db } => {
                if receiver == 0 { self.preamp_att_rx1 = db; }
                else { self.preamp_att_rx2 = db; }
                debug!("TCI: rx_preamp_att_ex RX{} = {} dB (signed)", receiver + 1, db);
            }
            // hpsdr-rs says 0,0 at connect, before it has a mode: not a band,
            // and the first push to the clients must be a real one.
            TciNotification::TxFilterBandEx { low: 0, high: 0 } => {}
            TciNotification::TxFilterBandEx { low, high } => {
                self.tx_filter_low_hz = low;
                self.tx_filter_high_hz = high;
                self.tx_filter_known = true;
                log::debug!("TCI: tx_filter_band_ex = {} .. {} Hz", low, high);
            }
            TciNotification::TxFrequencyEx { freq, band, rx2_enabled, tx_vfob } => {
                log::debug!("TCI: tx_frequency_ex = {} Hz (band={}, rx2={}, tx_vfob={})",
                    freq, band, rx2_enabled, tx_vfob);
            }
            TciNotification::RunCatExResponse { cat_cmd, response } => {
                self.answers_run_cat_ex = true;
                let cmd_upper = cat_cmd.to_uppercase();
                let resp_upper = response.to_uppercase();
                // Filter preset index responses (ZZFI##/ZZFJ##) replace the aux CAT poll.
                if cmd_upper.starts_with("ZZFI") {
                    if let Some(idx_str) = resp_upper.strip_prefix("ZZFI") {
                        if let Ok(idx) = idx_str.parse::<u8>() {
                            if idx != self.filter_index {
                                info!("TCI: filter preset RX1 = {} (was {})", idx, self.filter_index);
                                self.filter_index = idx;
                            }
                        }
                    }
                } else if cmd_upper.starts_with("ZZFJ") {
                    if let Some(idx_str) = resp_upper.strip_prefix("ZZFJ") {
                        if let Ok(idx) = idx_str.parse::<u8>() {
                            if idx != self.filter_rx2_index {
                                info!("TCI: filter preset RX2 = {} (was {})", idx, self.filter_rx2_index);
                                self.filter_rx2_index = idx;
                            }
                        }
                    }
                } else if cmd_upper.starts_with("ZZET") {
                    // TX-EQ (ZZET) query/echo: response is "ZZET1"/"ZZET0".
                    // Cache the state; if a WAV-playback bypass is pending,
                    // snapshot the operator's real setting and then turn
                    // TX-EQ off so we can restore it exactly afterwards.
                    if let Some(c) = resp_upper.strip_prefix("ZZET").and_then(|s| s.chars().next()) {
                        let on = c == '1';
                        self.thetis_txeq = on;
                        if self.txeq_bypass_pending {
                            // A restore that was due is the operator's state: Thetis
                            // still holds our own ZZET0.
                            let due = self.txeq_restore_due.take();
                            self.txeq_restore_sent = false;
                            let prior = due.unwrap_or(on);
                            self.txeq_bypass_saved = Some(prior);
                            self.txeq_bypass_pending = false;
                            self.txeq_bypass_active = true;
                            self.run_cat("ZZET0").await;
                            info!(
                                "Thetis TXEQ bypass: saved prior = {}, TX-EQ off{}",
                                if prior { "on" } else { "off" },
                                if due.is_some() { " (from the restore that was due)" } else { "" }
                            );
                        }
                    }
                } else {
                    log::debug!("TCI: run_cat_ex({}) -> {}", cat_cmd, response);
                }
            }
            TciNotification::DiversityEnableEx { enabled } => {
                // Log the edge, not the state - and for the phase/gain values
                // below, not even the edge while diversity is switched OFF. On a
                // station that never uses it, Thetis still pushes a phase and
                // two gains at every connect, and a number describing a feature
                // that is not running is not information. `Diversity = true`
                // here is what says the values start mattering. Thetis pushes its whole diversity
                // block on connect and again after START, so a station that has
                // never used diversity still got "Diversity = false" six times
                // per session - a line that reports nothing happening. Same rule
                // as the gain handler below, which already had it.
                if self.diversity_enabled != enabled {
                    self.diversity_enabled = enabled;
                    info!("TCI: Diversity = {}", enabled);
                } else {
                    log::debug!("TCI: Diversity = {} (unchanged)", enabled);
                }
            }
            TciNotification::VfoSourceEx { receiver, source } => {
                if self.ctun_recenter.note_vfo_source(receiver, source) {
                    info!(
                        "TCI: VFO source rx={} now {}: {}",
                        receiver,
                        if source == crate::ctun_recenter::VfoSource::Thetis { "thetis" } else { "tl" },
                        if source == crate::ctun_recenter::VfoSource::Thetis { "Thetis scrolls itself" } else { "server recenters" },
                    );
                }
            }
            TciNotification::RxOnlyEx { rx_only } => {
                // Dedup: TL2-3 fork pushes on every transition AND the SET-handler
                // still echoes inline (handleRxOnlyEx, TCIServer.cs ~2867), so the
                // TL-server can see two notifies for the same value on a SET. Log
                // only when the value actually changes; the broadcast vs handler-
                // echo race remains harmless because both carry identical state.
                if self.rx_only != rx_only {
                    self.rx_only = rx_only;
                    info!("TCI: RXOnly = {}", rx_only);
                }
            }
            TciNotification::DiversityRefEx { rx1_ref } => {
                let next = if rx1_ref { 0 } else { 1 };
                if self.diversity_ref != next {
                    self.diversity_ref = next;
                    info!("TCI: Diversity ref = RX{}", if rx1_ref { 1 } else { 2 });
                } else {
                    log::debug!("TCI: Diversity ref = RX{} (unchanged)", if rx1_ref { 1 } else { 2 });
                }
            }
            TciNotification::DiversitySourceEx { source } => {
                if self.diversity_source != source as u8 {
                    self.diversity_source = source as u8;
                    info!("TCI: Diversity source = {}", source);
                } else {
                    log::debug!("TCI: Diversity source = {} (unchanged)", source);
                }
            }
            TciNotification::DiversityGainEx { receiver, gain } => {
                // Thetis pushes this on every diversity tick (~10-20 Hz),
                // not just on change. Only log INFO on a real edge to keep
                // the log usable; intermediate same-value pushes go to
                // debug (suppressed at the default log level).
                let changed = if receiver == 0 {
                    let prev = self.diversity_gain_rx1;
                    self.diversity_gain_rx1 = gain;
                    prev != gain
                } else {
                    let prev = self.diversity_gain_rx2;
                    self.diversity_gain_rx2 = gain;
                    prev != gain
                };
                if changed && self.diversity_enabled {
                    info!("TCI: Diversity gain RX{} = {}", receiver + 1, gain);
                } else {
                    log::debug!("TCI: Diversity gain RX{} = {} (unchanged)", receiver + 1, gain);
                }
            }
            TciNotification::DiversityGainMultiEx { multi } => {
                let prev = self.diversity_gain_multi;
                self.diversity_gain_multi = multi;
                if prev != multi && self.diversity_enabled {
                    info!("TCI: Diversity GainMulti = {} (= {:.2}x)", multi, (multi as f32) / 100.0);
                } else {
                    log::debug!("TCI: Diversity GainMulti = {} (unchanged)", multi);
                }
            }
            TciNotification::DdcSampleRateEx { receiver, rate_hz } => {
                // TL2-1 fork per-RX echo. Overrides whatever the global iq_samplerate
                // (which sets both rx fields equal) just wrote, so we end up with the
                // actual per-RX state.
                let changed = if receiver == 0 {
                    let p = self.ddc_sample_rate_rx1;
                    self.ddc_sample_rate_rx1 = rate_hz;
                    p != rate_hz
                } else {
                    let p = self.ddc_sample_rate_rx2;
                    self.ddc_sample_rate_rx2 = rate_hz;
                    p != rate_hz
                };
                if changed {
                    info!("TCI: ddc_sample_rate_ex RX{} = {} Hz", receiver + 1, rate_hz);
                } else {
                    log::debug!("TCI: ddc_sample_rate_ex RX{} = {} Hz (unchanged)", receiver + 1, rate_hz);
                }
            }
            TciNotification::DiversityPhaseEx { phase } => {
                let prev = self.diversity_phase;
                self.diversity_phase = phase;
                if prev != phase && self.diversity_enabled {
                    info!("TCI: Diversity phase = {}", phase);
                } else {
                    log::debug!("TCI: Diversity phase = {} (unchanged)", phase);
                }
            }
            TciNotification::RxAudio { .. } | TciNotification::IqStream { .. } => {
                // These are routed directly to their channels by the reader task
                // They shouldn't arrive here, but ignore if they do
            }
            TciNotification::TxQueueReportEx(report) => {
                // What Thetis' own
                // TX queue did in the over that just ended, beside our ring line.
                dev_info!("{}", report.line());
            }
            TciNotification::TxQueueReportUnknownVersion { version } => {
                warn!("TCI: tx_queue_report_ex version {} not understood; ignored", version);
            }
            TciNotification::TxQueueReportUnreadable { line } => {
                // Out loud, so a broken line does not read as "the fork does not send".
                warn!("TCI: tx_queue_report_ex not readable; ignored: {}", line);
            }
            TciNotification::Disconnected => {
                warn!("TCI: WebSocket disconnected");
                self.handle_disconnect();
            }
        }
    }

    /// Send initialization commands after READY.
    /// Commands are grouped in batches with short delays to avoid overwhelming Thetis
    /// with a burst of 40+ commands (see Ramdor feedback, TCI prio #16).
    /// VOLUME is NOT set - user retains their own Thetis volume setting.
    async fn send_init_commands(&mut self) {
        let delay = tokio::time::Duration::from_millis(10);

        // Batch 1: Audio + IQ config and start
        self.send("AUDIO_SAMPLERATE:48000;").await;
        self.send("AUDIO_STREAM_SAMPLE_TYPE:float32;").await;
        let ch = if self.binaural { 2 } else { 1 };
        self.send(&format!("AUDIO_STREAM_CHANNELS:{};", ch)).await;
        self.send(&format!("AUDIO_STREAM_SAMPLES:{};", RX_AUDIO_SAMPLES_ASKED)).await;
        self.send("AUDIO_START:0;").await;
        self.send("AUDIO_START:1;").await;
        self.audio_started = true;
        self.send("IQ_START:0;").await;
        self.send("IQ_START:1;").await;
        self.iq_started = true;
        tokio::time::sleep(delay).await;

        // Batch 2: Sensor enables + VFO/mode queries (needed for spectrum display)
        self.send("RX_SENSORS_ENABLE:true,100;").await;
        self.send("TX_SENSORS_ENABLE:true,100;").await;
        self.send("VFO:0,0;").await;
        self.send("VFO:0,1;").await;
        self.send("VFO:1,0;").await;
        self.send("MODULATION:0;").await;
        self.send("MODULATION:1;").await;
        self.send("DDS:0;").await;
        self.send("DDS:1;").await;
        tokio::time::sleep(delay).await;

        // Batch 3: RX1 control state queries (standard TCI, v2.10.3.13+)
        self.send("agc_mode:0;").await;
        self.send("agc_gain:0;").await;
        self.send("rit_enable:0;").await;
        self.send("rit_offset:0;").await;
        self.send("xit_enable:0;").await;
        self.send("xit_offset:0;").await;
        self.send("sql_enable:0;").await;
        self.send("sql_level:0;").await;
        self.send("rx_nb_enable:0;").await;
        self.send("cw_keyer_speed;").await;
        self.send("vfo_lock:0,0;").await;
        self.send("vfo_lock:1,0;").await;
        self.send("rx_bin_enable:0;").await;
        self.send("rx_apf_enable:0;").await;
        self.send("rx_nf_enable:0;").await;
        self.send("rx_balance:0,0;").await;
        self.send("tune_drive:0;").await;
        self.send("mon_volume;").await;
        self.send("rx_nr_enable:0;").await;
        self.send("rx_anf_enable:0;").await;
        self.send("rx_volume:0,0;").await;
        tokio::time::sleep(delay).await;

        // Batch 4: RX2 control state queries
        self.send("agc_mode:1;").await;
        self.send("agc_gain:1;").await;
        self.send("sql_enable:1;").await;
        self.send("sql_level:1;").await;
        self.send("rx_nb_enable:1;").await;
        // Thetis says the NR step of RX2 at connect only with its option to send its state then.
        self.send("rx_nr_enable:1;").await;
        self.send("rx_bin_enable:1;").await;
        self.send("rx_apf_enable:1;").await;
        self.send("rx_nf_enable:1;").await;
        self.send("rx_volume:1,0;").await;
        tokio::time::sleep(delay).await;

        // Batch 5: Extension queries (capability-gated per command, or fork extensions)
        // Stock .14/.15 supports tx_profiles_ex without advertising the cap. Query is
        // harmless in fork-mode (Thetis re-pushes the same names list).
        self.send("tx_profiles_ex;").await;
        if self.has_cap("calibration_ex") || self.has_extensions() {
            self.send("calibration_ex:0;").await;
            self.send("calibration_ex:1;").await;
        }
        // Stock .14/.15 supports these _ex queries without advertising the caps.
        // Pushes echo back via rx_ctun_ex / agc_auto_ex / vfo_sync_ex notifications.
        self.send("rx_ctun_ex:0;").await;
        self.send("rx_ctun_ex:1;").await;
        self.send("agc_auto_ex;").await;
        self.send("vfo_sync_ex;").await;
        // Read the current TX modulation filter band at connect so the desktop
        // "Follow RX bandwidth" feature is available immediately. Without this
        // the server only learns the band when the operator first changes it in
        // Thetis (tx_filter_known stays false -> no push -> follow disabled until
        // a server restart happened to catch a push). Stock v2.10.3.14+; echoes
        // back via the tx_filter_band_ex notification.
        self.send("tx_filter_band_ex;").await;
        // Sentinel cap: enable_ex is canonical "diversity-suite present" indicator on the
        // TL2-fork (advertises per-command caps; presence of enable implies the rest).
        if self.has_cap("diversity_enable_ex") {
            self.send("diversity_enable_ex;").await;
            self.send("diversity_ref_ex;").await;
            self.send("diversity_source_ex;").await;
            self.send("diversity_gain_ex:0;").await;
            self.send("diversity_gain_ex:1;").await;
            self.send("diversity_phase_ex;").await;
        }
        if self.has_cap("diversity_gain_multi_ex") {
            self.send("diversity_gain_multi_ex;").await;
        }
        // Read Thetis' current RXOnly state so the TL-server knows the
        // pre-takeover value before it ever sets RX-only for an antenna.
        if self.has_cap("rx_only_ex") {
            self.send("rx_only_ex;").await;
        }

        info!("TCI: init commands sent (audio 48kHz float32, {} batches with {}ms delay)",
            5, delay.as_millis());
    }


    /// Write TX audio samples to the reader task for TX_CHRONO response
    pub fn write_tx_audio(&mut self, samples: &[f32]) {
        if let Some(ref tx) = self.tx_audio_tx {
            // A full channel lost TX audio without a word until build 105.
            if let Err(e) = tx.try_send(samples.to_vec()) {
                if let Some(line) = tx_audio_refused(&mut self.tx_audio_dropped, &mut self.tx_audio_last_gone, &e) {
                    warn!("{line}");
                }
            }
        }
    }

    /// What stands in the TX ring for Thetis's next request, in samples
    /// (48 kHz mono); `None` without a reader (build 193).
    pub fn tx_ring_level(&self) -> Option<usize> {
        self.tx_ring_level.as_ref().map(|l| l.load(Ordering::Relaxed))
    }

    fn handle_disconnect(&mut self) {
        self.connected = false;
        self.cmd_tx = None;
        self.bin_tx = None;
        self.notify_rx = None;
        self.rx1_audio_rx = None;
        self.rx2_audio_rx = None;
        self.bin_r_audio_rx = None;
        self.iq_rx1_rx = None;
        self.iq_rx2_rx = None;
        self.power_on = false;
        self.audio_started = false;
        self.iq_started = false;
        self.tx_audio_tx = None;
        self.tx_ring_level = None;
        self.tx_lead = None;
        self.server_caps.clear();
        // The next program on this address may be another one.
        self.sdr_identity = Default::default();
        // And its TX profiles are its own (build 20): a list left standing
        // went to every new client as "this radio software's", from a
        // program that sends none.
        self.tx_profile_names.clear();
        self.tx_profile_name.clear();
        self.tx_profile = 0;
        // What it said about VFO sync and the TX filter is its own; the next
        // one is asked again at READY (`vfo_sync_ex;`, `tx_filter_band_ex;`).
        // Left standing, a sync from a Thetis mirrored VFO A into RX2 of an
        // hpsdr-rs.
        self.vfo_sync_on = false;
        self.tx_filter_low_hz = 0;
        self.tx_filter_high_hz = 0;
        self.tx_filter_known = false;
        // The NR and NB steps too: both say theirs at connect, and one that says only "on"
        // would take over the step of the program before it.
        self.nr_level = 0;
        self.rx2_nr_level = 0;
        self.nb_enable = false;
        self.nb_level = 0;
        self.rx2_nb_level = 0;
        // Diversity likewise: the fork pushes its diversity block again at
        // connect, and a stock Thetis or hpsdr-rs never sets it. Left standing,
        // the phone opened a live null search under a grey DIV.
        self.diversity_enabled = false;
        // The next Thetis may not send the _ex sensors - and the values this
        // one left must not stand in for the meter (the getters prefer them)
        // until a PTT happens to clear them.
        self.sensors_ex_at = None;
        self.forget_sensor_values();
        // What Thetis was doing is unknown once it is gone. Left standing, a
        // TX or TUNE that was on at the moment of the drop would hold the PA
        // guard for good - the same class as the Yaesu `connected` gate
        // found on build 65, found here by asking the same question of Thetis.
        self.thetis_tx_active = false;
        self.trx_line = TrxLine::default();
        self.say_after_over();
        self.tune_unsaid = None;
        self.set_tune_active(false);
        self.forget_power();
        self.tune_rx = [false; 2];
        self.tune_ours = [false; 2];
        self.thetis_trx_rx = [false; 2];
        // With the TX it named: a stop for the next Thetis goes to receiver 0
        // until that one reports otherwise.
        self.thetis_tx_receiver = 0;
        // A volume asked of or reported by this Thetis is not the next one's;
        // the next connection's own report gives its first line.
        self.volume_trail = Default::default();
        // The next connection's first reports are first again (builds 213, 214).
        self.first_trx = FirstReport::default();
        self.first_tune = FirstReport::default();
        // Who tuned last is the fork's to say again on the next connection (build 218).
        self.ctun_recenter.forget_vfo_sources();
        // CTUN is the next program's to say, as the NR steps above: it is asked again at READY
        // (`rx_ctun_ex:0;`, `rx_ctun_ex:1;`). Left standing on, a program that does not answer for
        // a receiver would never have it switched on at its first tune.
        self.ctun = false;
        self.ctun_rx2 = false;
        // Whether the next Thetis answers run_cat_ex is its own to show (build 221).
        self.answers_run_cat_ex = false;
        // A ZZET question without an answer goes with its connection (build
        // 223). Our own ZZET0 is kept: the end of the playback undoes it.
        self.txeq_bypass_pending = false;
        // A restore READY already sent was kept only for that answer (build
        // 226); one not sent yet stays for the next READY.
        if std::mem::take(&mut self.txeq_restore_sent) && self.txeq_restore_due.take().is_some() {
            info!("Thetis TXEQ bypass: the restore went out at READY; not said again after this drop");
        }
    }

    /// Check if connected Thetis advertises a capability
    pub fn has_cap(&self, cap: &str) -> bool {
        self.server_caps.contains(cap)
    }

    /// Check if ThetisLink extensions are active (PA3GHM fork with extensions checkbox ON).
    /// The fork enables all extensions together via a single checkbox. We detect this by
    /// checking for `ctun_ex` which is always present when extensions are enabled.
    /// This is used as a proxy for caps that the fork doesn't individually advertise
    /// (e.g. rx_nr_enable_ex, rx_nb_enable_ex, tx_profiles_ex, calibration_ex).
    pub fn has_extensions(&self) -> bool {
        self.server_caps.contains("ctun_ex")
    }

    pub fn is_connected(&self) -> bool {
        self.connected
    }

    /// Our own TUNE is on (sent by this server and not yet turned off).
    pub fn tune_is_ours(&self) -> bool {
        self.we_tune.on()
    }

    /// TCI connections made so far (build 220).
    pub fn connection_count(&self) -> u64 {
        self.connections
    }

    /// The link as a test needs it (build 226): the link and its channel
    /// together, as `accept_stream` and `handle_disconnect` set them. Keep the
    /// returned end while the test sends; dropped, the next send ends the link.
    #[cfg(test)]
    pub(crate) fn set_link_for_test(&mut self, connected: bool, connections: u64) -> Option<mpsc::Receiver<String>> {
        self.connected = connected;
        self.connections = connections;
        if connected {
            let (tx, rx) = mpsc::channel::<String>(1024);
            self.cmd_tx = Some(tx);
            Some(rx)
        } else {
            self.cmd_tx = None;
            None
        }
    }

    /// Stop a TX Thetis was already making when the Amplitec position became
    /// RX-only (build 220). The TRX arm answers a new "on"; this one was on
    /// before the position changed. What goes out: `rx_only_stop_commands`.
    pub async fn force_thetis_tx_off(&mut self) {
        for cmd in rx_only_stop_commands(self.thetis_tx_receiver, self.tune_any_side()) {
            self.send(&cmd).await;
        }
    }

    // --- S-meter conversion ---

    /// Sentinel "no signal" dBm value sent when the windowed-mW source has no
    /// samples yet. Lies well below S0 (-127 dBm), so the client clamps it to
    /// the bottom of the arc with no risk of looking like a real reading.
    const SMETER_NO_DATA_DBM: f32 = -200.0;

    fn avg_mw_to_dbm(&self, window: &VecDeque<f32>, freq_hz: u64) -> f32 {
        if window.is_empty() {
            return Self::SMETER_NO_DATA_DBM;
        }
        let sum: f32 = window.iter().sum();
        let avg_mw = sum / window.len() as f32;
        let avg_dbm = 10.0 * avg_mw.log10();
        self.apply_s9_band_shift(avg_dbm, freq_hz)
    }

    /// Thetis "above-S9-frequency" convention:
    ///  - VFO < `s9_frequency_hz`: S9 = -73 dBm (HF scale, no shift)
    ///  - VFO ≥ `s9_frequency_hz`: S9 = -93 dBm (VHF/UHF - add 20 dB to dBm)
    /// The threshold is fork-pushed via `s9_frequency_ex` (user-configurable
    /// in Thetis Setup, Thetis default 30 MHz). When the fork isn't present
    /// the field defaults to 50 MHz (IARU Region 1) so stock Thetis behaves
    /// like a typical ham-rig out of the box.
    fn apply_s9_band_shift(&self, dbm: f32, freq_hz: u64) -> f32 {
        if freq_hz >= self.s9_frequency_hz { dbm + 20.0 } else { dbm }
    }

    pub fn smeter_avg(&self) -> f32 {
        // TCI sensor payload is already calibrated by Thetis before emission
        // (meter_cal + xvtr + 6m gain + preamp are baked into the pushed dBm),
        // so we pass the value straight through. Applying a second offset
        // would double-count and shift the S-meter ~1-2 S-units high.
        if let Some(dbm) = self.smeter_direct_dbm {
            self.apply_s9_band_shift(dbm, self.vfo_a_freq)
        } else {
            self.avg_mw_to_dbm(&self.smeter_window, self.vfo_a_freq)
        }
    }

    pub fn smeter_rx2_avg(&self) -> f32 {
        if let Some(dbm) = self.smeter_rx2_direct_dbm {
            self.apply_s9_band_shift(dbm, self.vfo_b_freq)
        } else {
            self.avg_mw_to_dbm(&self.smeter_rx2_window, self.vfo_b_freq)
        }
    }

    /// RX1 Sig source - peak-hold detector (~100 ms decay).
    /// Returns Avg as fallback when Thetis hasn't pushed the _ex format yet.
    pub fn smeter_sig(&self) -> f32 {
        if let Some(dbm) = self.smeter_sig_dbm {
            self.apply_s9_band_shift(dbm, self.vfo_a_freq)
        } else {
            self.smeter_avg()
        }
    }

    /// RX1 MaxBin source - highest single FFT bin in passband.
    pub fn smeter_peakbin(&self) -> f32 {
        if let Some(dbm) = self.smeter_peakbin_dbm {
            self.apply_s9_band_shift(dbm, self.vfo_a_freq)
        } else {
            self.smeter_avg()
        }
    }

    pub fn smeter_rx2_sig(&self) -> f32 {
        if let Some(dbm) = self.smeter_rx2_sig_dbm {
            self.apply_s9_band_shift(dbm, self.vfo_b_freq)
        } else {
            self.smeter_rx2_avg()
        }
    }

    pub fn smeter_rx2_peakbin(&self) -> f32 {
        if let Some(dbm) = self.smeter_rx2_peakbin_dbm {
            self.apply_s9_band_shift(dbm, self.vfo_b_freq)
        } else {
            self.smeter_rx2_avg()
        }
    }

    pub fn fwd_power_raw(&self) -> u16 {
        (self.fwd_power.watts(Instant::now()) * 10.0).round() as u16
    }

    /// SWR × 100, 100 until one is said; whatever the radio software says without a power.
    pub fn swr_x100(&self) -> u16 {
        ((self.swr * 100.0).round() as u16).max(100)
    }

    /// The power and the SWR start anew, with each over and each Tune: what stands is of the one
    /// before.
    fn forget_power(&mut self) {
        (self.fwd_power, self.swr) = (PowerHold::default(), 1.0);
    }

    /// Whether the radio software tunes. A Tune says once in the log what power it gave, or after how
    /// long it ended without one.
    fn set_tune_active(&mut self, on: bool) {
        if on == self.tune_active {
            return;
        }
        if let Some(since) = self.tune_unsaid.take() {
            info!("TCI: Tune ended after {:.1} s, the radio software said no power during it", since.elapsed().as_secs_f32());
        }
        self.tune_active = on;
        self.tune_unsaid = (on && !self.tx_active).then(Instant::now);
        // The power and the SWR of an over of ours go on through it.
        if !self.tx_active {
            self.forget_power();
        }
    }

    /// The values of the `_ex` sensor format, all eight: the getters prefer
    /// them over the plain average while they are there, and `smeter_raw_dbm`
    /// feeds the automatic spectrum calibration.
    fn forget_sensor_values(&mut self) {
        self.smeter_raw_dbm = [None; 2];
        self.smeter_direct_dbm = None;
        self.smeter_sig_dbm = None;
        self.smeter_peakbin_dbm = None;
        self.smeter_rx2_direct_dbm = None;
        self.smeter_rx2_sig_dbm = None;
        self.smeter_rx2_peakbin_dbm = None;
    }

    pub fn set_tx_active(&mut self, active: bool) {
        self.tx_keyed_here.store(active, Ordering::Relaxed);
        if active != self.tx_active {
            self.tx_active = active;
            self.smeter_window.clear();
            self.smeter_rx2_window.clear();
            self.forget_sensor_values();
            self.forget_power();
            self.tune_unsaid = None;
            self.say_after_over();
            self.after_over = (!active).then(|| AfterOver::new(Instant::now()));
        }
    }

    /// The readings after the last transmission to the log, as far as they came: the next one or the
    /// end of the connection was there before the one that closes them.
    fn say_after_over(&mut self) {
        if let Some(a) = self.after_over.take() {
            info!("{}", a.line());
        }
    }


    // Setter methods (set_vfo_a_freq, set_mode, etc.) moved to tci_commands.rs
}

// --- WebSocket writer task ---

async fn tci_writer_task(
    mut ws_write: futures_util::stream::SplitSink<
        tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>,
        Message,
    >,
    mut cmd_rx: mpsc::Receiver<String>,
    mut bin_rx: mpsc::Receiver<Vec<u8>>,
) {
    loop {
        tokio::select! {
            Some(cmd) = cmd_rx.recv() => {
                if let Err(e) = ws_write.send(Message::Text(cmd.into())).await {
                    warn!("TCI write error: {}", e);
                    break;
                }
            }
            Some(data) = bin_rx.recv() => {
                if let Err(e) = ws_write.send(Message::Binary(data.into())).await {
                    warn!("TCI binary write error: {}", e);
                    break;
                }
            }
            else => break,
        }
    }
}

/// The TX audio waiting for Thetis's next TX_CHRONO request - one place for the
/// three paths that feed it. It is filled from the server's jitter
/// buffer, which is not tied to TX, and emptied by Thetis's
/// requests, which stop at TRX off. What is left when the next over starts was
/// cut from the end of the previous one; since build 105 it is dropped there
/// instead of going out first (decided after the twelfth measurement).
/// Reachable in the crate for the replay of the transmit chain (`tx_replay`,
/// build 246).
pub(crate) struct TxRing {
    ring: VecDeque<f32>,
    last_feed: Option<Instant>,
    over: OverStats,
    /// Silence padded since the last audio came in, and in how many requests:
    /// a gap once more audio follows, the over's end when a TRX off comes
    /// first (build 183; the TRX off since build 280).
    pending_pad: (usize, u32),
    /// The ring's length after every feed and take, for the playout tick
    /// (build 193, `pull_extra_for_ring_below`).
    level: Arc<AtomicUsize>,
    /// Requests from Thetis the ring could not answer in full yet, oldest
    /// first (build 195, `request`).
    waiting: VecDeque<Waiting>,
    /// The last TRX-off count of the server seen (build 196, `note_trx_off`).
    trx_off_seen: u64,
    /// How long a request waits before it is padded: `TX_HOLD_MAX`, another
    /// only in the replay (build 255).
    hold_max: std::time::Duration,
    /// The audio an over gathers before its first answer, in samples
    /// (`tx_lead_samples`): 0 for Thetis. `primed` once it stood there, or the
    /// first request waited `lead_hold`; cleared at a TRX off and a new over.
    lead: usize,
    primed: bool,
}

/// How long the highest forward power stands: a reading of speech falls between two syllables,
/// and the clients ask only ten times a second.
const POWER_HOLD: std::time::Duration = std::time::Duration::from_secs(1);

/// The forward power as the clients get it: the highest of the last `POWER_HOLD`, then the last one
/// said. That one stays, for a radio software that says only changes.
#[derive(Default)]
struct PowerHold {
    /// The readings that can still be the highest, the highest first; the last one is the last said.
    readings: VecDeque<(Instant, f32)>,
}

impl PowerHold {
    fn take(&mut self, watts: f32, now: Instant) {
        while self.readings.back().is_some_and(|(_, w)| *w <= watts) {
            self.readings.pop_back();
        }
        self.readings.push_back((now, watts));
        while self.readings.len() > 1 && self.readings.front().is_some_and(|(t, _)| now.saturating_duration_since(*t) > POWER_HOLD) {
            self.readings.pop_front();
        }
    }

    fn watts(&self, now: Instant) -> f32 {
        let recent = self.readings.iter().find(|(t, _)| now.saturating_duration_since(*t) <= POWER_HOLD);
        recent.or(self.readings.back()).map_or(0.0, |(_, w)| *w)
    }
}

/// The NR or NB step after a message of the radio software. Each change comes as two messages, one
/// with the step (`rx_nr_enable_ex:0,true,3;`) and one without (`rx_nr_enable:0,true;`): Thetis
/// sends the one without first, hpsdr-rs last. The one without says on or off and leaves the step.
fn step_said(what: &str, receiver: u32, held: u8, enabled: bool, level: Option<u8>) -> u8 {
    match (enabled, level) {
        (false, _) => 0,
        (true, Some(level)) => level.max(1),
        (true, None) => {
            if held > 1 {
                info!("TCI: RX{} {} on, no step said: stays {}", receiver + 1, what, held);
            }
            held.max(1)
        }
    }
}

/// The lead for hpsdr-rs, in ms: more than the 100 ms it asks ahead, so its
/// first requests are answered at once. hpsdr-rs asks until what it holds plus
/// what it asked comes to 100 ms, and counts what it asked as there; with the
/// ring at 0 every late frame was a block of silence on the air. With 130 ms
/// the first 100 ms go at once and 30 ms stay here. It costs that much delay at
/// the start of an over. Thetis keeps its own lead, and gets none.
///
/// The ceiling: until the lead stands here the first request waits
/// `lead_hold`, this lead plus `TX_HOLD_MAX`. hpsdr-rs sets its count of open
/// requests back to 0 when no answer came for 500 ms since the start of its
/// transmission or its last answer, and then asks again; `lead_hold` stays well
/// under that (the test holds it under 300 ms), so no request is asked twice.
pub(crate) const HPSDR_TX_LEAD_MS: usize = 130;

/// The lead the TX ring builds at an over's start for this radio software, in
/// samples of the ring (48 kHz mono).
pub(crate) fn tx_lead_samples(hpsdr_rs: bool) -> usize {
    if hpsdr_rs { HPSDR_TX_LEAD_MS * 48 } else { 0 }
}

/// A TX_CHRONO request from Thetis, kept until there is audio for it (build
/// 195): with what is needed to answer it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Waiting {
    /// Mono samples, whatever the channels (`tx_request_samples`).
    pub(crate) n: usize,
    pub(crate) at: Instant,
    pub(crate) sample_rate: u32,
    pub(crate) format: u32,
    pub(crate) channels: u32,
}

/// The longest a request waits for audio before it gets what there is, padded
/// with silence (build 195: 150 ms, judged right on 13-10; 100 ms as part of
/// tuning B, 2026-10-19, build 258). Thetis counts an
/// open request as audio to come for 250 ms after its last request and then
/// asks again for all of it (`cmaster.cs`, `serviceTCITxProtocol`); this stays
/// well under that, so Thetis never asks twice and no answer lands on top of a
/// second one.
pub(crate) const TX_HOLD_MAX: std::time::Duration = std::time::Duration::from_millis(100);

/// What one over did to the ring, to tell the two hypotheses for a leftover
/// apart (build 105): a lead built up before Thetis started asking (`first_ready`
/// and `lowest` stay high), or audio that came in after Thetis stopped asking
/// (`fed_after_take`). `taken_after_feed` makes a 0 left unambiguous:
/// nothing left, or fetched after the last audio came in.
#[derive(Default, Debug, Clone, Copy, PartialEq)]
pub(crate) struct OverStats {
    /// How many of the over's first feeds were logged with their peak.
    first_feeds_logged: u8,
    first_ready: Option<usize>,
    lowest: Option<usize>,
    fed_after_take: usize,
    taken_after_feed: usize,
    /// Samples Thetis got as silence because the ring was empty, while more
    /// audio came in afterwards with no TRX off between - and in how many
    /// requests. A hard step to zero and back: the click a listener hears
    /// (build 183; across a split of TX_OVER_GAP since build 280).
    padded_mid: usize,
    short_mid: u32,
    /// Samples pushed out of the full ring by newer audio (build 185).
    overflow: usize,
    /// Audio that came 30-200 ms after the one before instead of ~20: a tick
    /// that brought nothing, and the lead it cost (ms beyond the 20) - build
    /// 192, the measurement of why the lead runs down inside an over.
    feed_gaps: u32,
    feed_gap_late_ms: u64,
    /// The largest TX_CHRONO request, in samples.
    largest_request: usize,
    /// When Thetis first asked in this over, and what stood in the ring at its
    /// first request one second or more after that (build 193: where the lead
    /// of the first request goes; the lead at the last request read 0 in every
    /// over of build 192).
    first_request_at: Option<Instant>,
    lead_1s: Option<usize>,
    /// When the first `FIRST_REQUESTS` requests came, in ms after the first,
    /// and how many did (build 194: does Thetis ask its own queue full in one
    /// burst at the start of MOX? `cmaster.cs`, `serviceTCITxProtocol`).
    first_requests: [u16; FIRST_REQUESTS],
    first_requests_seen: usize,
    /// Requests answered later than they came, the longest wait, those that
    /// got silence at `TX_HOLD_MAX`, and those never answered - dropped at TRX
    /// off (build 195; a new over keeps them waiting, `feed`).
    held: u32,
    held_max_ms: u64,
    silence_at_limit: u32,
    dropped_waiting: u32,
    /// The lead this over waits for before its first answer, in samples, set
    /// where the over begins (0: none, Thetis), and when it stood there or the
    /// wait was given up, in ms after the first request (build 10 of 2.14.2);
    /// `None` while nothing was answered.
    lead_wanted: usize,
    primed_after_ms: Option<u64>,
    lead_given_up: bool,
}

/// How many requests at the start of an over are timed (build 194).
const FIRST_REQUESTS: usize = 8;

/// A feed this much later than the one before counts as a gap in the feeding
/// (build 192); `TX_OVER_GAP` and more is a new over.
const TX_FEED_GAP: std::time::Duration = std::time::Duration::from_millis(30);
/// The pace the server feeds at: one frame per playout tick - the 20 ms of
/// `playout_tick` in `network.rs` (a second place on purpose: the tick is an
/// `interval` there, this only reads it).
const TX_FEED_PACE_MS: u64 = 20;

/// Below this many samples in the ring (two 20 ms frames at 48 kHz) when a
/// playout tick begins, the tick pulls a second frame - if the jitter buffer
/// holds more than its target, frames it would otherwise trim away later
/// (build 193; field test 2026-10-13: a late feed became silence at Thetis
/// almost one to one, while the jitter buffer threw more away to catch up than
/// the ring padded). The receive side has the same shape
/// (`frames_for_tick` in sdr-remote-logic); the server does not depend on that
/// crate and the units differ, so the rule is here a second time on purpose.
pub const TX_RING_LOW: usize = 2 * 960;

/// Whether a playout tick pulls a second frame (build 193): the ring stood
/// below `ring_low` when the tick began, and after the first pull the jitter
/// buffer still holds more than its target. Never more than the excess: the
/// buffer's cushion against the line's jitter stays where it is. The total
/// delay (buffer plus ring) does grow, by the ring's cushion: ~20-40 ms, at
/// most ~40-60 ms, and only in overs whose ring ran low - what the trim would
/// have thrown away now stands in the ring. That cushion is
/// what covers the next late feed. The mark: Thetis's `TX_RING_LOW` in
/// samples, a Yaesu's lead in ms against its sound card's ring in ms (build
/// 278), the replay's knob (build 255). Asked by `tx_recover::play_tick` for
/// Thetis and the radios alike since build 288.
pub fn pull_extra_for_ring_below(ring_low: usize, ring_at_tick: Option<usize>, jitter_depth: usize, jitter_target: u32) -> bool {
    matches!(ring_at_tick, Some(level) if level < ring_low) && jitter_depth > jitter_target as usize
}

/// The previous over, reported when the next one starts.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct OverReport {
    stats: OverStats,
    left: usize,
}

/// How many of an over's first feeds `feed` logs with their peak.
const OVER_FIRST_FEEDS_LOGGED: u8 = 3;

/// No TX audio for this long: the next audio starts a new over.
const TX_OVER_GAP: std::time::Duration = std::time::Duration::from_millis(200);

impl TxRing {
    fn new() -> Self {
        TxRing {
            ring: VecDeque::with_capacity(TX_RING_CAPACITY),
            last_feed: None,
            over: OverStats::default(),
            pending_pad: (0, 0),
            level: Arc::new(AtomicUsize::new(0)),
            waiting: VecDeque::new(),
            trx_off_seen: 0,
            hold_max: TX_HOLD_MAX,
            lead: 0,
            primed: false,
        }
    }

    /// The lead an over gathers before its first answer, in samples (0: none).
    pub(crate) fn set_lead(&mut self, samples: usize) {
        self.lead = samples;
    }

    /// How long the first request of an over waits for the lead: the lead's own
    /// time, then the hold any request gets.
    fn lead_hold(&self) -> std::time::Duration {
        std::time::Duration::from_millis((self.lead / 48) as u64) + self.hold_max
    }

    /// A ring that publishes its length to `level` (build 193).
    pub(crate) fn with_level(level: Arc<AtomicUsize>) -> Self {
        TxRing { level, ..TxRing::new() }
    }

    /// The same ring with another hold than `TX_HOLD_MAX` (the replay, build 255).
    #[cfg_attr(not(any(test, feature = "naspelen")), allow(dead_code))]
    pub(crate) fn with_hold_max(self, hold_max: std::time::Duration) -> Self {
        TxRing { hold_max, ..self }
    }

    /// Add TX audio. When this audio starts a new over (after `TX_OVER_GAP`
    /// without any) it returns the previous over's report and drops what that
    /// over left behind. `None` within an over and for the very first over.
    pub(crate) fn feed(&mut self, samples: &[f32], now: Instant) -> Option<OverReport> {
        let new_over = self.last_feed.map_or(true, |t| now.duration_since(t) >= TX_OVER_GAP);
        // Audio came after silence was handed out: that silence was a gap
        // inside the MOX - also when the gap was long enough to start a new
        // over here; it goes in the over it fell in. A TRX off between made it
        // the over's end and cleared it (`note_trx_off`, build 280; until then
        // a gap of TX_OVER_GAP or more counted nowhere).
        self.over.padded_mid += self.pending_pad.0;
        self.over.short_mid += self.pending_pad.1;
        // Waiting requests stay at a new over: a
        // gap of TX_OVER_GAP inside one MOX starts a new over here, and Thetis
        // still counts them as open - dropped, it asked nothing more for 250
        // ms and played zeros. After MOX off they are gone already.
        let report = if new_over && self.last_feed.is_some() {
            Some(OverReport { stats: self.over, left: self.ring.len() })
        } else {
            None
        };
        if new_over {
            // Old by definition: it belongs to the previous over.
            self.ring.clear();
            self.over = OverStats::default();
            self.primed = false;
            self.over.lead_wanted = self.lead;
            // hpsdr-rs asks from its MOX on, before the client's first audio is
            // here: those requests wait into this over, and its first request is
            // the oldest of them, with nothing in the ring yet.
            if let Some(w) = self.waiting.front() {
                self.over.first_ready = Some(0);
                self.over.first_request_at = Some(w.at);
            }
        } else {
            // A late feed inside the over (build 192).
            if let Some(last) = self.last_feed {
                let since = now.duration_since(last);
                if since >= TX_FEED_GAP {
                    self.over.feed_gaps += 1;
                    self.over.feed_gap_late_ms += (since.as_millis() as u64).saturating_sub(TX_FEED_PACE_MS);
                }
            }
        }
        // The peak of the over's first three feeds: what the client's first
        // frames carried (build 5 of 2.14.4: an encoder running on from the
        // previous over put a short burst of its end there).
        if self.over.first_feeds_logged < OVER_FIRST_FEEDS_LOGGED {
            let peak = samples.iter().fold(0.0f32, |m, s| m.max(s.abs()));
            dev_info!("TX ring: feed {} of this over, {} ms, peak {:.4}", self.over.first_feeds_logged + 1, samples.len() / 48, peak);
            self.over.first_feeds_logged += 1;
        }
        self.pending_pad = (0, 0);
        self.last_feed = Some(now);
        if self.over.first_ready.is_some() {
            self.over.fed_after_take += samples.len();
        }
        self.over.taken_after_feed = 0;
        // A chunk bigger than the whole ring keeps its newest part. The loop alone
        // spun forever then - the ring empty and still "too full" - and with it the
        // TCI reader (found by the test of build 104; chunks are 20 ms in practice).
        let cut = samples.len().saturating_sub(TX_RING_CAPACITY);
        self.over.overflow += cut;
        let samples = &samples[cut..];
        while self.ring.len() + samples.len() > TX_RING_CAPACITY {
            self.ring.pop_front();
            self.over.overflow += 1;
        }
        self.ring.extend(samples);
        self.level.store(self.ring.len(), Ordering::Relaxed);
        report
    }

    /// Feed and, at an over's start, say what the previous one did.
    fn feed_and_report(&mut self, samples: &[f32]) {
        if let Some(r) = self.feed(samples, Instant::now()) {
            dev_info!("{}", over_line(&r));
            if let Some(line) = over_loss_line(&r) {
                warn!("{line}");
            }
        }
    }

    /// A request answered at once with what there is, zero-padded - the way
    /// every request went until build 195; kept for the tests of the
    /// statistics.
    #[cfg(test)]
    fn take(&mut self, n: usize) -> Vec<f32> {
        self.take_at(n, Instant::now())
    }

    #[cfg(test)]
    fn take_at(&mut self, n: usize, now: Instant) -> Vec<f32> {
        self.arrive(n, now);
        self.answer(n)
    }

    /// A TX_CHRONO request (build 195): answered now if the ring holds all of
    /// it and nothing older waits, else kept until audio comes or it has
    /// waited `TX_HOLD_MAX`. Answering with silence put that silence in
    /// Thetis's own queue behind the speech: at every start of MOX Thetis asks
    /// 100 ms at once, the ring held 40-80 ms of it, and the rest went out as
    /// silence after the first words (field test 2026-10-13, 24 of 34 overs).
    pub(crate) fn request(&mut self, w: Waiting) -> Vec<(Waiting, Vec<f32>)> {
        self.arrive(w.n, w.at);
        self.waiting.push_back(w);
        self.answer_ready(w.at)
    }

    /// The waiting requests that can be answered at `now`, oldest first: in
    /// full from the ring, or padded once they waited `TX_HOLD_MAX`.
    pub(crate) fn answer_ready(&mut self, now: Instant) -> Vec<(Waiting, Vec<f32>)> {
        let mut out = Vec::new();
        while let Some(&w) = self.waiting.front() {
            let waited = now.saturating_duration_since(w.at);
            // The over's lead first: nothing goes out before it stands here, or
            // before the first request waited `lead_hold`.
            if !self.primed {
                if self.lead > 0 && self.ring.len() < self.lead && waited < self.lead_hold() {
                    break;
                }
                self.primed = true;
                if self.lead > 0 {
                    self.over.lead_wanted = self.lead;
                    self.over.primed_after_ms =
                        self.over.first_request_at.map(|t| now.saturating_duration_since(t).as_millis() as u64);
                    self.over.lead_given_up = self.ring.len() < self.lead;
                }
            }
            let full = self.ring.len() >= w.n;
            if !full && waited < self.hold_max {
                break;
            }
            self.waiting.pop_front();
            if waited > std::time::Duration::ZERO {
                self.over.held += 1;
                self.over.held_max_ms = self.over.held_max_ms.max(waited.as_millis() as u64);
            }
            if !full {
                self.over.silence_at_limit += 1;
            }
            out.push((w, self.answer(w.n)));
        }
        out
    }

    /// Thetis ended MOX, or a new over began: the waiting requests belong to a
    /// queue Thetis has emptied, and an answer now would wait in Thetis until
    /// its next MOX (`handleBinaryFrame` does not look at MOX; build 195).
    fn drop_waiting(&mut self) {
        self.over.dropped_waiting += self.waiting.len() as u32;
        self.waiting.clear();
    }

    /// The server's TRX-off count as the reader sees it: a change drops the
    /// waiting requests (build 196), and the silence handed out since the last
    /// audio was the over's end, not a gap (build 280).
    pub(crate) fn note_trx_off(&mut self, count: u64) {
        if count != self.trx_off_seen {
            self.trx_off_seen = count;
            self.drop_waiting();
            self.pending_pad = (0, 0);
            self.primed = false;
        }
    }

    /// When the oldest waiting request reaches `TX_HOLD_MAX`, or, before the
    /// over's lead stood here, `lead_hold`.
    pub(crate) fn next_deadline(&self) -> Option<Instant> {
        let hold = if self.primed || self.lead == 0 { self.hold_max } else { self.lead_hold() };
        self.waiting.front().map(|w| w.at + hold)
    }

    /// What a request tells about the over when it comes: the lead at the
    /// first, a second later, and the time of the first eight (builds 192-194).
    fn arrive(&mut self, n: usize, now: Instant) {
        if self.over.first_ready.is_none() {
            self.over.first_ready = Some(self.ring.len());
            self.over.first_request_at = Some(now);
        } else if self.over.lead_1s.is_none()
            && self.over.first_request_at.is_some_and(|t| now.duration_since(t) >= std::time::Duration::from_secs(1))
        {
            self.over.lead_1s = Some(self.ring.len());
        }
        if let Some(first) = self.over.first_request_at {
            let i = self.over.first_requests_seen;
            if i < FIRST_REQUESTS {
                self.over.first_requests[i] = now.duration_since(first).as_millis().min(u16::MAX as u128) as u16;
                self.over.first_requests_seen += 1;
            }
        }
        self.over.largest_request = self.over.largest_request.max(n);
    }

    /// Up to `n` samples for a TX_CHRONO answer, zero-padded.
    fn answer(&mut self, n: usize) -> Vec<f32> {
        let mut audio = vec![0.0f32; n];
        let available = self.ring.len().min(n);
        if available < n && self.last_feed.is_some() {
            self.pending_pad.0 += n - available;
            self.pending_pad.1 += 1;
        }
        for slot in audio.iter_mut().take(available) {
            *slot = self.ring.pop_front().unwrap_or(0.0);
        }
        let now_len = self.ring.len();
        self.over.lowest = Some(self.over.lowest.map_or(now_len, |l| l.min(now_len)));
        self.over.fed_after_take = 0;
        self.over.taken_after_feed += available;
        self.level.store(self.ring.len(), Ordering::Relaxed);
        audio
    }
}

/// What the TX ring to Thetis lost in an over, said for a user once per over,
/// not only in the developer's over line (waarborg 11): audio pushed out of
/// the full ring by newer audio, silence padded mid-over because the ring was
/// empty, and requests answered with silence at the hold limit. Requests
/// dropped at TRX off are the normal end of an over and stay in the
/// developer's line. Audio pushed out while the radio software asked for
/// nothing in the over (`first_ready` unset) was never on the air: said as
/// such, not as a hole.
fn over_loss_line(r: &OverReport) -> Option<String> {
    // Rounded up: a loss under 1 ms is not "0 ms".
    let ms = |n: usize| n.div_ceil(48);
    let asked = r.stats.first_ready.is_some();
    let mut parts = Vec::new();
    if r.stats.overflow > 0 {
        if asked {
            parts.push(format!("{} ms pushed out of the full ring by newer audio", ms(r.stats.overflow)));
        } else {
            parts.push(format!(
                "{} ms pushed out of the full ring while the radio software asked for none (nothing on the air)",
                ms(r.stats.overflow)
            ));
        }
    }
    if r.stats.padded_mid > 0 {
        parts.push(format!("{} ms of silence in {} request(s) while the ring was empty", ms(r.stats.padded_mid), r.stats.short_mid));
    }
    if r.stats.silence_at_limit > 0 {
        parts.push(format!("{} request(s) answered with silence at the {} ms limit", r.stats.silence_at_limit, TX_HOLD_MAX.as_millis()));
    }
    if parts.is_empty() {
        return None;
    }
    let on_air = (r.stats.overflow > 0 && asked) || r.stats.padded_mid > 0 || r.stats.silence_at_limit > 0;
    let tail = if on_air { "; the transmitted audio has a hole there" } else { "" };
    Some(format!("TX audio to Thetis, previous over: {}{}", parts.join("; "), tail))
}

/// The over line, built in one place so its arguments can be pinned by a test
/// (only the text was pinned, not the order).
fn over_line(r: &OverReport) -> String {
    let ms = |n: usize| n / 48; // 48 kHz mono
    let opt = |n: Option<usize>| n.map_or("-".to_string(), |n| ms(n).to_string());
    let seen = &r.stats.first_requests[..r.stats.first_requests_seen];
    let firsts = if seen.is_empty() {
        "-".to_string()
    } else {
        seen.iter().map(|t| format!("+{}", t)).collect::<Vec<_>>().join(" ")
    };
    // The lead an over gathers is the reserve here: "lead" is already the
    // ring's level at the first request, further on in this line.
    let lead = match (r.stats.lead_wanted, r.stats.primed_after_ms) {
        (0, _) => "no reserve".to_string(),
        (want, Some(after)) if r.stats.lead_given_up => format!("reserve of {} ms given up after {} ms", ms(want), after),
        (want, Some(after)) => format!("reserve of {} ms there after {} ms", ms(want), after),
        (want, None) => format!("reserve of {} ms, nothing answered", ms(want)),
    };
    // The field-log line for the TX ring (builds 105, 183,
    // 185, 192, 193, 194).
    format!(
        "TX ring, previous over: {} ms ready at Thetis's first request, lowest {} ms after a request, \
         {} ms fed after its last request, {} ms taken after the last audio, {} ms left - dropped, \
         {} ms padded with silence before more audio came, in {} request(s), {} ms pushed out by newer audio, \
         {} feed gap(s) {} ms late in all, requests up to {} ms, lead {} ms at the first request and {} ms one second later, first requests at {} ms, \
         held {} request(s) up to {} ms, {} answered with silence at the {} ms limit, {} dropped at TRX off, {}",
        opt(r.stats.first_ready),
        opt(r.stats.lowest),
        ms(r.stats.fed_after_take),
        ms(r.stats.taken_after_feed),
        ms(r.left),
        ms(r.stats.padded_mid),
        r.stats.short_mid,
        ms(r.stats.overflow),
        r.stats.feed_gaps,
        r.stats.feed_gap_late_ms,
        ms(r.stats.largest_request),
        opt(r.stats.first_ready),
        opt(r.stats.lead_1s),
        firsts,
        r.stats.held,
        r.stats.held_max_ms,
        r.stats.silence_at_limit,
        // The hold as it runs: 150 ms written in the text until build 258.
        TX_HOLD_MAX.as_millis(),
        r.stats.dropped_waiting,
        lead
    )
}

/// A command that puts a carrier on the air: what `send` refuses while the TX
/// gate is shut. TCI: `trx`, `tune` and `keyer` on, CW text (`cw_msg`,
/// `cw_macros`, `cw_terminal`). CAT through `run_cat_ex`: `ZZTX1`, `ZZTU1`, CW
/// text (`ZZKY`, `ZZKM`) and VOX on (`ZZVE1`).
fn keys_the_transmitter(cmd: &str) -> bool {
    // Thetis runs every command of a frame (it splits on `;`), so every one is judged.
    cmd.split(';').any(keys_the_transmitter_once)
}

/// A command that takes away the radio software's own receive-only
/// (`rx_only_ex:false`, `run_cat_ex:ZZTI0`): what `send` refuses while the
/// position is RX-only. Not on the TX gate: after a safety loss the gate stays
/// shut, and leaving an RX-only antenna must still end receive-only.
fn lifts_receive_only(cmd: &str) -> bool {
    cmd.split(';').map(str::trim).any(|part| {
        let lower = part.to_ascii_lowercase();
        lower == "rx_only_ex:false" || lower.starts_with("run_cat_ex:zzti0")
    })
}

/// One command of a frame, for `keys_the_transmitter`.
fn keys_the_transmitter_once(cmd: &str) -> bool {
    let body = cmd.trim();
    let Some((head, args)) = body.split_once(':') else {
        return false;
    };
    let arg = |i: usize| args.split(',').nth(i).map(|a| a.trim().to_ascii_lowercase());
    match head.trim().to_ascii_lowercase().as_str() {
        "trx" | "tune" | "keyer" => arg(1).as_deref() == Some("true"),
        "cw_msg" | "cw_macros" | "cw_terminal" => true,
        "run_cat_ex" => {
            let zz = args.trim().to_ascii_uppercase();
            ["ZZTX1", "ZZTU1", "ZZKY", "ZZKM", "ZZVE1"].iter().any(|c| zz.starts_with(c))
        }
        _ => false,
    }
}

/// A TRX off for Thetis, on either receiver (build 196). In either case:
/// `ZZTX0` through `send_cat` goes out as `trx:0,false;` (`cat_to_tci`), and
/// Thetis reads both.
fn is_trx_off(cmd: &str) -> bool {
    cmd.get(..4).is_some_and(|head| head.eq_ignore_ascii_case("TRX:"))
        && cmd.trim_end_matches(';').split(',').nth(1).is_some_and(|v| v.eq_ignore_ascii_case("false"))
}

/// Send the answers to Thetis's requests (build 195).
///
/// An answer that finds no room is counted and said (`CountedTx`): until
/// build 10 of 2.14.4 a bare `let _ =`, a hole in the transmitted audio with
/// nothing in the log.
fn send_tx_answers(chrono_bin_tx: &crate::queue_report::CountedTx<Vec<u8>>, answers: Vec<(Waiting, Vec<f32>)>) {
    for (w, audio) in answers {
        let frame = build_tx_answer(w.sample_rate, w.format, w.channels, &audio);
        chrono_bin_tx.try_send(frame);
    }
}

/// TX audio requests left unanswered because no ThetisLink client holds the
/// PTT, counted per transmission of the radio software. A request in a
/// transmission in which one of ours already came through the gate is the tail
/// of our own over (our PTT lets go first, the radio software stops a moment
/// later): not answered either, and counted apart, so the field sees the tail
/// as a line of its own instead of as a line that is missing.
#[derive(Debug, Default)]
struct UnkeyedAsks {
    count: u32,
    tail: u32,
}

/// What a transmission of the radio software left unanswered, at its end.
#[derive(Debug, PartialEq, Eq)]
struct UnansweredAtEnd {
    /// Requests in a transmission no client of ours keyed.
    unkeyed: Option<u32>,
    /// Requests after our own over, in its tail.
    tail: Option<u32>,
}

impl UnkeyedAsks {
    /// One unanswered request. True for the first one counted in a
    /// transmission no client of ours keyed: the line is said then.
    fn ask(&mut self, asked_this_transmission: bool) -> bool {
        if asked_this_transmission {
            self.tail += 1;
            return false;
        }
        self.count += 1;
        self.count == 1
    }

    /// The radio software ended its transmission: the counts to say, once.
    fn transmission_ended(&mut self) -> UnansweredAtEnd {
        let n = std::mem::take(&mut self.count);
        let t = std::mem::take(&mut self.tail);
        UnansweredAtEnd { unkeyed: (n > 0).then_some(n), tail: (t > 0).then_some(t) }
    }
}

/// The "TCI TRX" line: the radio software's state when it differs from ours,
/// once until the two agree again. It remembers what the line last said, not
/// what the radio software last reported: hpsdr-rs repeats its state every
/// second, and a state that only becomes foreign on our side (our PTT lets go
/// while it keeps transmitting) must still be said.
#[derive(Debug, Default)]
struct TrxLine {
    said: Option<bool>,
}

impl TrxLine {
    /// `on_air`: the radio software's state after this report; `ours`: our PTT.
    fn note(&mut self, on_air: bool, ours: bool) -> Option<&'static str> {
        if on_air == ours {
            self.said = None;
            return None;
        }
        if self.said == Some(on_air) {
            return None;
        }
        self.said = Some(on_air);
        Some(if on_air { "TX" } else { "RX" })
    }
}

// --- WebSocket reader task ---

async fn tci_reader_task(
    mut ws_read: futures_util::stream::SplitStream<
        tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>,
    >,
    notify_tx: mpsc::Sender<TciNotification>,
    rx1_audio_tx: mpsc::Sender<Vec<f32>>,
    rx2_audio_tx: mpsc::Sender<Vec<f32>>,
    bin_r_audio_tx: mpsc::Sender<Vec<f32>>,
    iq_rx1_tx: crate::iq_queue::IqSender,
    iq_rx2_tx: crate::iq_queue::IqSender,
    mut tx_audio_rx: mpsc::Receiver<Vec<f32>>,
    chrono_bin_tx: mpsc::Sender<Vec<u8>>,
    tx_ring_level: Arc<AtomicUsize>,
    tx_lead: Arc<AtomicUsize>,
    tx_off_count: Arc<AtomicU64>,
    tx_keyed_here: Arc<AtomicBool>,
) {
    // What the reader hands on and finds no room for is counted and said
    // (`queue_report::CountedTx`). The notifications (a frequency, a mode,
    // TRX) went with a bare `let _ =` until build 9 of 2.14.4: a lost TRX off
    // left the clients on an old state with nothing in the log. A receive
    // audio frame lost on one side of binaural and not the other moves left
    // and right apart.
    let gone = "the receive loop is gone";
    let notify_tx = crate::queue_report::CountedTx::new(
        notify_tx,
        "TCI notification",
        gone,
        "the clients may show an old state of the radio",
    );
    let rx1_audio_tx = crate::queue_report::CountedTx::new(
        rx1_audio_tx,
        "TCI RX1 audio frame",
        gone,
        "this receiver's audio has a hole where they fall",
    );
    let rx2_audio_tx = crate::queue_report::CountedTx::new(
        rx2_audio_tx,
        "TCI RX2 audio frame",
        gone,
        "this receiver's audio has a hole where they fall",
    );
    let bin_r_audio_tx = crate::queue_report::CountedTx::new(
        bin_r_audio_tx,
        "TCI BinR audio frame",
        gone,
        "binaural right loses a frame the left keeps",
    );
    // The answers to Thetis's requests go to the writer; one that finds no
    // room leaves a hole in the transmitted audio, so it is counted and said.
    let chrono_bin_tx = crate::queue_report::CountedTx::new(
        chrono_bin_tx,
        "TCI TX audio answer",
        "the connection's writer is gone",
        "the transmitted audio has a hole where they fall",
    );
    // TX audio ring buffer for low-latency TX_CHRONO response
    let mut tx_ring = TxRing::with_level(tx_ring_level);
    tx_ring.trx_off_seen = tx_off_count.load(Ordering::Relaxed);
    let mut audio_debug_rx0 = false;
    // Each receiver's audio message sizes on this connection (`RxAudioSizes`).
    let mut audio_size: [RxAudioSizes; 2] = Default::default();
    let mut audio_debug_rx1 = false;
    let mut audio_debug_bin_r = false;
    // Dropped IQ frames per receiver (index 0 = RX1, 1 = RX2).
    let mut iq_drops: [u64; 2] = [0, 0];
    // Receive audio per second against what its frames announce (RX1, RX2).
    let mut audio_rate: [crate::tci_audio_rate::AudioRate; 2] = Default::default();
    // The TRX-off count at the last TX_CHRONO line: one line per transmission.
    let mut chrono_said_at: Option<u64> = None;
    // TX audio requests left unanswered in this transmission of the radio
    // software (no client of ours keyed it): said once, counted at its end.
    let mut unkeyed_asks = UnkeyedAsks::default();
    loop {
        // Drain any pending TX audio into ring buffer (non-blocking), and
        // answer the requests it is enough for, or that waited too long.
        while let Ok(samples) = tx_audio_rx.try_recv() {
            tx_ring.feed_and_report(&samples);
        }
        tx_ring.set_lead(tx_lead.load(Ordering::Relaxed));
        tx_ring.note_trx_off(tx_off_count.load(Ordering::Relaxed));
        send_tx_answers(&chrono_bin_tx, tx_ring.answer_ready(Instant::now()));
        let deadline = tx_ring.next_deadline();

        let msg_result = tokio::select! {
            msg = ws_read.next() => {
                match msg {
                    Some(r) => r,
                    None => break,
                }
            }
            Some(samples) = tx_audio_rx.recv() => {
                // TX audio arrived while waiting for WebSocket message
                tx_ring.feed_and_report(&samples);
                continue; // Go back to draining + waiting
            }
            // The oldest waiting request reached its limit (build 195).
            _ = tokio::time::sleep_until(tokio::time::Instant::from_std(deadline.unwrap_or_else(Instant::now))),
                if deadline.is_some() => {
                continue;
            }
        };
        match msg_result {
            Ok(Message::Text(text)) => {
                let text_str: &str = &text;
                for line in text_str.split('\n') {
                    let line = line.trim();
                    if line.is_empty() {
                        continue;
                    }
                    // run_cat_ex payload contains embedded `;` (wrapped CAT command + response).
                    // Splitting on `;` would truncate it, so handle as single command first.
                    if line.to_lowercase().starts_with("run_cat_ex:") {
                        if let Some(notif) = parse_tci_text(line) {
                            notify_tx.try_send(notif);
                        }
                        continue;
                    }
                    // TCI commands end with ; but may have multiple per line
                    for cmd in line.split(';') {
                        let cmd = cmd.trim();
                        if cmd.is_empty() {
                            continue;
                        }
                        if let Some(notif) = parse_tci_text(cmd) {
                            if let TciNotification::Trx { active: false, .. } = notif {
                                // MOX ended: Thetis emptied its queue (build 195).
                                // And the next transmission gets its TX_CHRONO line,
                                // also when Thetis ended this one itself (2.13.3
                                // build 13): the server's TRX-off count does not see that.
                                tx_ring.drop_waiting();
                                chrono_said_at = None;
                                let ended = unkeyed_asks.transmission_ended();
                                if let Some(n) = ended.unkeyed {
                                    dev_info!("TCI TX_CHRONO: {} request(s) left unanswered in a transmission no ThetisLink client keyed", n);
                                }
                                if let Some(n) = ended.tail {
                                    dev_info!("TCI TX_CHRONO: {} request(s) after an over of our own left unanswered, in its tail", n);
                                }
                            }
                            notify_tx.try_send(notif);
                        }
                    }
                }
            }
            Ok(Message::Binary(data)) => {
                if data.len() < TCI_HEADER_SIZE { continue; }
                let receiver = u32::from_le_bytes([data[0], data[1], data[2], data[3]]);
                let sample_rate = u32::from_le_bytes([data[4], data[5], data[6], data[7]]);
                let format = u32::from_le_bytes([data[8], data[9], data[10], data[11]]);
                let length = u32::from_le_bytes([data[20], data[21], data[22], data[23]]);
                let stream_type = u32::from_le_bytes([data[24], data[25], data[26], data[27]]);
                let channels = u32::from_le_bytes([data[28], data[29], data[30], data[31]]);
                let payload = &data[TCI_HEADER_SIZE..];

                // Log first audio frame per receiver (one-shot diagnostics)
                if stream_type == STREAM_TYPE_RX_AUDIO {
                    if receiver == 0 && !audio_debug_rx0 {
                        audio_debug_rx0 = true;
                        dev_info!("TCI AUDIO RX1: rate={} format={} length={} channels={} payload_bytes={}",
                            sample_rate, format, length, channels, payload.len());
                    }
                    if receiver == 1 && !audio_debug_rx1 {
                        audio_debug_rx1 = true;
                        dev_info!("TCI AUDIO RX2: rate={} format={} length={} channels={} payload_bytes={}",
                            sample_rate, format, length, channels, payload.len());
                    }
                }

                match stream_type {
                    STREAM_TYPE_RX_AUDIO => {
                        let (left, right) = decode_audio_payload_stereo(payload, format, length, channels);
                        let r = receiver.min(1) as usize;
                        if let Some(news) = audio_size[r].note(left.len()) {
                            let (level, line) = rx_audio_size_line(["RX1", "RX2"][r], &news, sample_rate);
                            log::log!(level, "{line}");
                        }
                        if let Some(report) = audio_rate[r].note(Instant::now(), left.len(), sample_rate) {
                            // A source off its announced rate is a fault a user should
                            // see; the first window of one that keeps time is a measurement.
                            let line = report.line(["RX1", "RX2"][r]);
                            if report.off() {
                                info!("{line}");
                            } else {
                                dev_info!("{line}");
                            }
                        }
                        let tx = if receiver == 0 { &rx1_audio_tx } else { &rx2_audio_tx };
                        // Counted and said (`CountedTx`, build 150 by hand).
                        tx.try_send(left);
                        // Send right channel (binaural) only for RX1 and only when stereo
                        if receiver == 0 && !right.is_empty() {
                            if !audio_debug_bin_r {
                                info!("TCI BinR: first stereo R channel ({} samples)", right.len());
                                audio_debug_bin_r = true;
                            }
                            bin_r_audio_tx.try_send(right);
                        }
                    }
                    STREAM_TYPE_IQ => {
                        let iq_pairs = decode_iq_payload(payload, format, length, channels);
                        let tx = if receiver == 0 { &iq_rx1_tx } else { &iq_rx2_tx };
                        // A full queue means the consumer of this receiver is not
                        // keeping up, and the dropped frame is a hole in the VRX
                        // audio built from this stream. That used to be a bare
                        // `let _ =`: no counter, no line in the log, so a channel
                        // could sound consistently broken with nothing to point at.
                        if let Err(reason) = tx.try_send(sample_rate, iq_pairs) {
                            let i = receiver.min(1) as usize;
                            let n = &mut iq_drops[i];
                            *n += 1;
                            if crate::queue_report::to_say(*n) {
                                warn!(
                                    "TCI RX{} IQ frame dropped ({}): {} so far; the VRX on this receiver loses audio where they fall",
                                    i + 1, reason, n
                                );
                            }
                        }
                    }
                    STREAM_TYPE_TX_CHRONO => {
                        // Drain any pending TX audio into ring buffer
                        while let Ok(samples) = tx_audio_rx.try_recv() {
                            tx_ring.feed_and_report(&samples);
                        }
                        // Keyed on the radio software itself, or by another
                        // program: not ours to answer, not even with silence.
                        // Nor the tail of our own over, which is counted apart.
                        if !tx_keyed_here.load(Ordering::Relaxed) {
                            if unkeyed_asks.ask(chrono_said_at.is_some()) {
                                dev_info!("TCI TX_CHRONO: the radio software asks for TX audio while no ThetisLink client holds the PTT; not answered, so it keeps its own microphone");
                            }
                            continue;
                        }

                        // Answer with audio, now or as soon as it comes; silence
                        // only after TX_HOLD_MAX (build 195).
                        let n = tx_request_samples(length, channels);
                        // What the server asks, once per MOX (2.13.3 build 12):
                        // the channels decide how the answer is built.
                        let said_at = tx_off_count.load(Ordering::Relaxed);
                        if chrono_said_at != Some(said_at) {
                            chrono_said_at = Some(said_at);
                            dev_info!("TCI TX_CHRONO: the first request of this transmission asks {} values in {} channel(s), {} samples, rate {}, format {}",
                                length, channels, n, sample_rate, format);
                        }
                        let waiting = Waiting { n, at: Instant::now(), sample_rate, format, channels };
                        tx_ring.note_trx_off(tx_off_count.load(Ordering::Relaxed));
                        send_tx_answers(&chrono_bin_tx, tx_ring.request(waiting));
                    }
                    _ => {}
                }
            }
            Ok(Message::Close(_)) | Err(_) => break,
            _ => {}
        }
    }
    // Every way out of the loop ends here - Close, an error, and a stream that
    // simply ends (`None`, which used to break without a word). Sent with a
    // wait for room rather than try_send, so a full queue cannot lose it; and
    // the consumer treats the channel closing as a disconnect regardless.
    let _ = notify_tx.sender().send(TciNotification::Disconnected).await;
}


// Parser functions, binary decoders, and mode conversion moved to tci_parser.rs
/// TUNE as Thetis reports it, one flag over both receivers.
///
/// Thetis sends `tune:1,…` when VFO B is the TX VFO - the same one transmitter,
/// reported on the other receiver. Both writers of the TUNE state go through
/// here (the notification, and the server's own `set_tune`), so neither can
/// leave the other's receiver behind: on build 65 `set_tune` was found writing
/// the flag directly, and a receiver-1 TUNE could then be pushed away by a
/// server-sent TUNE OFF. Returns whether any receiver is tuning.
pub(crate) fn merge_tune(rx: &mut [bool; 2], receiver: usize, active: bool) -> bool {
    if receiver < 2 {
        rx[receiver] = active;
    }
    rx[0] || rx[1]
}

#[cfg(test)]
mod tx_ring_tests {
    use super::*;
    use std::time::Duration;

    /// The lead for hpsdr-rs (build 10 of 2.14.2): an over answers nothing until
    /// 130 ms stand in the ring, then everything that waits at once; the next
    /// over, after a TRX off, gathers its lead again, and one whose audio stops
    /// short gives the wait up at `lead_hold`. Without a lead (Thetis) a request
    /// the ring can answer goes at once.
    #[test]
    fn an_over_with_a_lead_answers_once_the_lead_stands_there() {
        assert_eq!(tx_lead_samples(true), 130 * 48);
        assert_eq!(tx_lead_samples(false), 0, "Thetis: no lead");
        let ask = |at| Waiting { n: 480, at, sample_rate: 48_000, format: 3, channels: 2 };
        let ms = |t: Instant, n: u64| t + Duration::from_millis(n);
        let t0 = Instant::now();
        let mut r = TxRing::new();
        r.set_lead(tx_lead_samples(true));
        // Over 1: hpsdr-rs asks 100 ms at once while the audio comes in.
        r.feed(&[0.1; 960], t0);
        for _ in 0..10 {
            assert!(r.request(ask(t0)).is_empty(), "the lead is not there yet");
        }
        assert_eq!(r.next_deadline(), Some(ms(t0, 230)), "the lead's time, then the hold");
        for i in 1..6 {
            r.feed(&[0.1; 960], ms(t0, 20 * i));
            assert!(r.answer_ready(ms(t0, 20 * i)).is_empty(), "{} ms in the ring", (i + 1) * 20);
        }
        r.feed(&[0.1; 960], ms(t0, 120));
        let a = r.answer_ready(ms(t0, 120));
        assert_eq!(a.len(), 10, "all that wait, at once");
        assert!(a.iter().all(|(_, audio)| audio.iter().all(|&s| s == 0.1)), "audio, no silence");
        assert_eq!(r.ring.len(), 7 * 960 - 4800, "40 ms stay");
        assert_eq!(r.request(ask(ms(t0, 130))).len(), 1, "after the lead, answered at once");
        // Over 2, after a pause alone: the lead again.
        let t1 = ms(t0, 1_000);
        let rep = r.feed(&[0.2; 960], t1).expect("a new over");
        assert_eq!((rep.stats.lead_wanted, rep.stats.primed_after_ms, rep.stats.lead_given_up), (130 * 48, Some(120), false));
        assert!(r.request(ask(t1)).is_empty(), "the second over waits for its lead too");
        r.feed(&[0.2; 960], ms(t1, 20));
        assert!(r.answer_ready(ms(t1, 229)).is_empty(), "still waiting");
        let a = r.answer_ready(ms(t1, 230));
        assert_eq!(a.len(), 1, "given up at lead_hold: what there is");
        assert_eq!((r.over.primed_after_ms, r.over.lead_given_up), (Some(230), true));
        // A TRX off and a new MOX too soon for a new over: the lead again as well.
        r.note_trx_off(1);
        r.feed(&[0.2; 960], ms(t1, 150));
        assert!(r.request(ask(ms(t1, 150))).is_empty(), "after a TRX off, the lead again");
        // No lead: Thetis's way, unchanged.
        let mut thetis = TxRing::new();
        thetis.feed(&[0.1; 960], t0);
        assert_eq!(thetis.request(ask(t0)).len(), 1, "answered at once");
        assert_eq!(thetis.next_deadline(), None);
        let rep = thetis.feed(&[0.1; 960], ms(t0, 1_000)).unwrap();
        assert_eq!((rep.stats.lead_wanted, rep.stats.primed_after_ms), (0, None));
    }

    /// One over after another, without a restart: the report of the previous over
    /// and the drop of its leftover (build 105).
    #[test]
    fn an_over_start_reports_the_previous_over_and_drops_its_leftover() {
        let t0 = Instant::now();
        let mut r = TxRing::new();
        assert_eq!(r.feed(&[0.1; 960], t0), None, "the first over ever: nothing to report");
        r.feed(&[0.1; 960], t0 + Duration::from_millis(20));
        // Thetis asks for 1500: 1920 were ready, 420 stay.
        assert_eq!(r.take(1500).len(), 1500);
        // One more chunk after the last request: audio that came after Thetis stopped.
        r.feed(&[0.1; 960], t0 + Duration::from_millis(40));
        let t1 = t0 + Duration::from_millis(40) + TX_OVER_GAP;
        let rep = r.feed(&[0.2; 960], t1).expect("a new over reports the previous one");
        assert_eq!(rep.stats.first_ready, Some(1920));
        assert_eq!(rep.stats.lowest, Some(420));
        assert_eq!(rep.stats.fed_after_take, 960, "fed after Thetis's last request");
        assert_eq!(rep.stats.taken_after_feed, 0);
        assert_eq!(rep.left, 1380);
        // The leftover is dropped: this over starts with its own audio.
        assert_eq!(r.ring.len(), 960);
        assert_eq!(r.take(10)[0], 0.2, "the previous over's audio does not go out");
        // A short pause is the same over: no report, nothing dropped.
        assert_eq!(r.feed(&[0.2; 960], t1 + Duration::from_millis(199)), None);
        // An over that Thetis empties after the last audio: 0 left, and it says
        // it was taken - a 0 that is not ambiguous.
        r.take(5000);
        let rep = r.feed(&[0.3; 960], t1 + Duration::from_millis(199) + TX_OVER_GAP).unwrap();
        assert_eq!(rep.left, 0);
        assert_eq!(rep.stats.fed_after_take, 0);
        assert_eq!(rep.stats.taken_after_feed, 950 + 960, "taken after the last audio came in");
        // An over Thetis never asked from: no first request, everything left.
        let rep = r.feed(&[0.4; 10], t1 + Duration::from_secs(5)).unwrap();
        assert_eq!((rep.stats.first_ready, rep.left), (None, 960));
    }

    /// A feed 30-200 ms after the one before is a gap in the feeding, with the
    /// lead it cost; the requests and the lead at the first and last are
    /// recorded (build 192, a measurement).
    #[test]
    fn a_late_feed_inside_an_over_is_counted() {
        let t0 = Instant::now();
        let mut r = TxRing::new();
        r.feed(&[0.1; 960], t0);
        r.take(2048);
        r.feed(&[0.1; 960], t0 + Duration::from_millis(20)); // on time
        r.feed(&[0.1; 960], t0 + Duration::from_millis(80)); // 60 ms after: 40 late
        r.feed(&[0.1; 960], t0 + Duration::from_millis(100)); // on time
        r.take(960);
        r.feed(&[0.1; 960], t0 + Duration::from_millis(190)); // 90 ms after: 70 late
        r.take(480);
        let rep = r.feed(&[0.2; 960], t0 + Duration::from_secs(5)).unwrap();
        assert_eq!((rep.stats.feed_gaps, rep.stats.feed_gap_late_ms), (2, 40 + 70));
        assert_eq!(rep.stats.largest_request, 2048);
        assert_eq!(rep.stats.first_ready, Some(960));
    }

    /// The lead one second after the first request: at the first request a
    /// second or more later, once, and never at the first itself; the ring
    /// publishes its length after every feed and take (build 193).
    #[test]
    fn the_lead_one_second_in_is_recorded_once() {
        let t0 = Instant::now();
        let level = Arc::new(AtomicUsize::new(0));
        let mut r = TxRing::with_level(level.clone());
        r.feed(&[0.1; 2880], t0);
        assert_eq!(level.load(Ordering::Relaxed), 2880);
        r.take_at(960, t0);
        assert_eq!(level.load(Ordering::Relaxed), 1920);
        // Keep the over going: nothing for TX_OVER_GAP would start a new one.
        for ms in [150, 300, 450, 600, 750, 900] {
            r.feed(&[], t0 + Duration::from_millis(ms));
        }
        r.take_at(960, t0 + Duration::from_millis(999));
        assert_eq!(r.over.lead_1s, None, "not yet a second");
        r.feed(&[0.1; 960], t0 + Duration::from_millis(1000));
        r.take_at(480, t0 + Duration::from_millis(1000));
        assert_eq!(r.over.lead_1s, Some(1920), "what stood there at that request");
        r.take_at(480, t0 + Duration::from_millis(1100));
        assert_eq!(r.over.lead_1s, Some(1920), "only once");
        assert_eq!(level.load(Ordering::Relaxed), 960);
        let rep = r.feed(&[0.2; 960], t0 + Duration::from_secs(5)).unwrap();
        assert_eq!((rep.stats.first_ready, rep.stats.lead_1s), (Some(2880), Some(1920)));
        // The next over starts clean.
        r.take_at(960, t0 + Duration::from_secs(5));
        assert_eq!((r.over.first_ready, r.over.lead_1s), (Some(960), None));
    }

    /// The first eight requests of an over are timed from the first, the rest
    /// not, and the next over starts again (build 194).
    #[test]
    fn the_first_requests_are_timed() {
        let t0 = Instant::now();
        let mut r = TxRing::new();
        r.feed(&[0.1; 4800], t0);
        for ms in [0, 0, 1, 2, 3, 20, 40, 60, 80, 100] {
            r.take_at(960, t0 + Duration::from_millis(ms));
        }
        assert_eq!(r.over.first_requests_seen, 8, "only the first eight");
        assert_eq!(r.over.first_requests, [0, 0, 1, 2, 3, 20, 40, 60]);
        let rep = r.feed(&[0.2; 960], t0 + Duration::from_secs(5)).unwrap();
        assert!(over_line(&rep).contains("first requests at +0 +0 +1 +2 +3 +20 +40 +60 ms,"));
        r.take_at(960, t0 + Duration::from_secs(5) + Duration::from_millis(7));
        assert_eq!((r.over.first_requests_seen, r.over.first_requests[0]), (1, 0), "the next over starts at +0");
    }

    fn w(n: usize, at: Instant) -> Waiting {
        Waiting { n, at, sample_rate: 48000, format: 3, channels: 1 }
    }

    /// The burst at the start of MOX: what the ring holds is answered at once,
    /// the rest waits for audio instead of going out as silence, oldest first
    /// (build 195).
    #[test]
    fn a_request_waits_for_audio_instead_of_silence() {
        let t0 = Instant::now();
        let mut r = TxRing::new();
        r.feed(&[0.1; 2880], t0); // 60 ms
        let mut now_answered = Vec::new();
        for i in 0..5 {
            now_answered.extend(r.request(w(960, t0 + Duration::from_micros(i))));
        }
        assert_eq!(now_answered.len(), 3, "60 ms answered at once");
        assert!(now_answered.iter().all(|(_, a)| a.iter().all(|&x| x == 0.1)), "with speech, not silence");
        assert_eq!(r.waiting.len(), 2);
        assert_eq!(r.next_deadline(), Some(t0 + Duration::from_micros(3) + TX_HOLD_MAX));
        r.feed(&[0.2; 960], t0 + Duration::from_millis(20));
        let a = r.answer_ready(t0 + Duration::from_millis(20));
        assert_eq!(a.len(), 1);
        assert_eq!(a[0].0.at, t0 + Duration::from_micros(3), "the oldest first");
        assert!(a[0].1.iter().all(|&x| x == 0.2));
        r.feed(&[0.3; 960], t0 + Duration::from_millis(40));
        assert_eq!(r.answer_ready(t0 + Duration::from_millis(40)).len(), 1);
        assert_eq!(r.next_deadline(), None);
        let rep = r.feed(&[0.4; 960], t0 + Duration::from_secs(5)).unwrap();
        assert_eq!((rep.stats.held, rep.stats.held_max_ms, rep.stats.silence_at_limit), (2, 39, 0));
        assert_eq!((rep.stats.padded_mid, rep.stats.short_mid), (0, 0), "no silence at the start");
    }

    /// Without audio a request gets silence at `TX_HOLD_MAX`, not before; a
    /// newer one does not overtake it (build 195).
    #[test]
    fn a_request_gets_silence_at_the_limit() {
        let t0 = Instant::now();
        let mut r = TxRing::new();
        r.feed(&[0.1; 480], t0);
        assert!(r.request(w(960, t0)).is_empty(), "half a request: wait");
        assert!(r.answer_ready(t0 + TX_HOLD_MAX - Duration::from_millis(1)).is_empty());
        let a = r.answer_ready(t0 + TX_HOLD_MAX);
        assert_eq!(a.len(), 1);
        assert_eq!((a[0].1[479], a[0].1[480]), (0.1, 0.0), "what there was, then silence");
        assert_eq!((r.over.silence_at_limit, r.over.held, r.over.held_max_ms), (1, 1, 100));
        // A full request behind an empty older one waits its turn.
        r.feed(&[0.2; 10], t0 + TX_HOLD_MAX);
        assert!(r.request(w(960, t0 + TX_HOLD_MAX)).is_empty());
        assert!(r.request(w(5, t0 + TX_HOLD_MAX)).is_empty(), "no overtaking");
    }

    /// The ring as it runs holds `TX_HOLD_MAX`, 100 ms by value (150 until build
    /// 258); another hold (the replay, build 255) pads at its own limit and not at
    /// 100. The low
    /// mark of the second pull is `TX_RING_LOW` unless the replay names another.
    #[test]
    fn the_hold_and_the_low_mark_as_they_run_and_as_the_replay_sets_them() {
        assert_eq!(TX_HOLD_MAX, Duration::from_millis(100));
        assert_eq!(TxRing::new().hold_max, TX_HOLD_MAX);
        let t0 = Instant::now();
        let mut r = TxRing::new().with_hold_max(Duration::from_millis(150));
        assert!(r.request(w(960, t0)).is_empty());
        assert_eq!(r.next_deadline(), Some(t0 + Duration::from_millis(150)));
        assert!(r.answer_ready(t0 + Duration::from_millis(149)).is_empty());
        assert_eq!(r.answer_ready(t0 + Duration::from_millis(150)).len(), 1, "padded at its own limit");
        assert_eq!(TX_RING_LOW, 2 * 960);
        assert!(pull_extra_for_ring_below(TX_RING_LOW, Some(TX_RING_LOW - 1), 5, 4));
        assert!(!pull_extra_for_ring_below(960, Some(TX_RING_LOW - 1), 5, 4), "a lower mark: no second pull");
        assert!(pull_extra_for_ring_below(960, Some(959), 5, 4));
    }

    /// Waiting requests are dropped when MOX ends - at the server's own TRX
    /// off and at Thetis's `trx:..,false` - and not at a new over of the ring
    /// inside one MOX (builds 195, 196).
    #[test]
    fn waiting_requests_drop_at_trx_off_and_live_through_a_new_over() {
        let body_count = |needle: &str| {
            let src = include_str!("tci.rs");
            sdr_remote_core::source_text::production_code(src).matches(needle).count()
        };
        let t0 = Instant::now();
        let mut r = TxRing::new();
        r.feed(&[0.1; 10], t0);
        r.request(w(960, t0));
        r.drop_waiting();
        assert_eq!((r.waiting.len(), r.over.dropped_waiting), (0, 1));
        assert!(r.answer_ready(t0 + Duration::from_secs(1)).is_empty(), "nothing goes out late");
        // A gap inside one MOX starts a new over of the ring, and the request
        // waiting then gets the new audio.
        r.request(w(960, t0 + Duration::from_millis(200)));
        let rep = r.feed(&[0.2; 960], t0 + Duration::from_millis(250)).unwrap();
        assert_eq!(rep.stats.dropped_waiting, 1, "only the one at TRX off");
        let a = r.answer_ready(t0 + Duration::from_millis(250));
        assert_eq!(a.len(), 1);
        assert!(a[0].1.iter().all(|&x| x == 0.2), "answered with the new audio");
        assert_eq!((r.over.silence_at_limit, r.over.dropped_waiting), (0, 0));
        // The server's own TRX off drops them at once; the same count again
        // does nothing.
        r.request(w(960, t0 + Duration::from_millis(260)));
        r.note_trx_off(0);
        assert_eq!(r.waiting.len(), 1);
        r.note_trx_off(1);
        assert_eq!((r.waiting.len(), r.over.dropped_waiting), (0, 1));
        r.request(w(960, t0 + Duration::from_millis(270)));
        r.note_trx_off(1);
        assert_eq!(r.waiting.len(), 1, "no second drop on the same count");
        assert!(is_trx_off("TRX:0,false;") && is_trx_off("TRX:1,false;"));
        assert!(is_trx_off("trx:0,false;"), "ZZTX0 through send_cat (build 197)");
        assert!(!is_trx_off("TRX:0,true,tci;") && !is_trx_off("TRX:0,true;") && !is_trx_off("TRX:0;"));
        assert_eq!(body_count("tx_ring.note_trx_off(tx_off_count.load(Ordering::Relaxed));"), 2);
        assert_eq!(body_count("if parts().any(is_trx_off) {"), 1);
        assert_eq!(body_count("self.tx_off_count.fetch_add(1, Ordering::Relaxed);"), 1);
        // And the count is read before anything is answered, at the top of the
        // loop and before a request (after it, the limit's
        // silence went out first - the fault of 195).
        let src = include_str!("tci.rs");
        let body = &sdr_remote_core::source_text::production_code(src);
        let note = "tx_ring.note_trx_off(tx_off_count.load(Ordering::Relaxed));
";
        assert!(body.contains(&format!("        {}        send_tx_answers(&chrono_bin_tx, tx_ring.answer_ready(Instant::now()));", note)));
        assert!(body.contains(&format!("                        {}                        send_tx_answers(&chrono_bin_tx, tx_ring.request(waiting));", note)));
        assert_eq!(body_count("self.tx_off_count.clone(),"), 1);
        // The reader drops them on Thetis's own `trx:..,false`, answers through
        // `request`, and wakes for the limit.
        let src = include_str!("tci.rs");
        let body = &sdr_remote_core::source_text::production_code(src);
        assert_eq!(body.matches("if let TciNotification::Trx { active: false, .. } = notif {").count(), 1);
        assert_eq!(body.matches("tx_ring.drop_waiting();").count(), 1);
        assert_eq!(body.matches("send_tx_answers(&chrono_bin_tx, tx_ring.request(waiting));").count(), 1);
        assert_eq!(body.matches("send_tx_answers(&chrono_bin_tx, tx_ring.answer_ready(Instant::now()));").count(), 1);
        assert_eq!(body.matches("if deadline.is_some() => {").count(), 1);
        assert!(!body.contains("tx_ring.take("), "no answer around the waiting line");
    }

    /// The line's arguments in their order: every field of the report lands in
    /// its own place.
    #[test]
    fn the_over_line_puts_every_field_in_its_place() {
        let stats = OverStats {
            first_feeds_logged: 0,
            first_ready: Some(48 * 101),
            lowest: Some(48 * 102),
            fed_after_take: 48 * 103,
            taken_after_feed: 48 * 104,
            padded_mid: 48 * 106,
            short_mid: 107,
            overflow: 48 * 108,
            feed_gaps: 109,
            feed_gap_late_ms: 110,
            largest_request: 48 * 111,
            first_request_at: None,
            lead_1s: Some(48 * 112),
            first_requests: [0, 1, 113, 0, 0, 0, 0, 0],
            first_requests_seen: 3,
            held: 114,
            held_max_ms: 115,
            silence_at_limit: 116,
            dropped_waiting: 117,
            lead_wanted: 48 * 118,
            primed_after_ms: Some(119),
            lead_given_up: false,
        };
        let line = over_line(&OverReport { stats, left: 48 * 105 });
        assert_eq!(
            line,
            "TX ring, previous over: 101 ms ready at Thetis's first request, lowest 102 ms after a request, \
             103 ms fed after its last request, 104 ms taken after the last audio, 105 ms left - dropped, \
             106 ms padded with silence before more audio came, in 107 request(s), 108 ms pushed out by newer audio, \
             109 feed gap(s) 110 ms late in all, requests up to 111 ms, lead 101 ms at the first request and 112 ms one second later, first requests at +0 +1 +113 ms, \
             held 114 request(s) up to 115 ms, 116 answered with silence at the 100 ms limit, 117 dropped at TRX off, \
             reserve of 118 ms there after 119 ms"
        );
        let given_up = over_line(&OverReport { stats: OverStats { lead_given_up: true, ..stats }, left: 0 });
        assert!(given_up.ends_with(", reserve of 118 ms given up after 119 ms"));
        let unanswered = over_line(&OverReport { stats: OverStats { primed_after_ms: None, ..stats }, left: 0 });
        assert!(unanswered.ends_with(", reserve of 118 ms, nothing answered"));
        assert_eq!(
            over_loss_line(&OverReport { stats, left: 0 }).as_deref(),
            Some("TX audio to Thetis, previous over: 108 ms pushed out of the full ring by newer audio; 106 ms of silence in 107 request(s) while the ring was empty; 116 request(s) answered with silence at the 100 ms limit; the transmitted audio has a hole there")
        );
        assert_eq!(over_loss_line(&OverReport { stats: OverStats::default(), left: 0 }), None, "nothing lost, nothing said");
        // Requests dropped at TRX off: the normal end of an over.
        let ended = OverStats { dropped_waiting: 3, ..OverStats::default() };
        assert_eq!(over_loss_line(&OverReport { stats: ended, left: 0 }), None);
        // Pushed out while nothing was asked: not a hole on the air.
        let unasked = OverStats { overflow: 20, ..OverStats::default() };
        assert_eq!(
            over_loss_line(&OverReport { stats: unasked, left: 0 }).as_deref(),
            Some("TX audio to Thetis, previous over: 1 ms pushed out of the full ring while the radio software asked for none (nothing on the air)"),
            "and a loss under 1 ms is not 0 ms"
        );
        let empty = OverStats { padded_mid: 96, short_mid: 2, ..OverStats::default() };
        assert_eq!(
            over_loss_line(&OverReport { stats: empty, left: 0 }).as_deref(),
            Some("TX audio to Thetis, previous over: 2 ms of silence in 2 request(s) while the ring was empty; the transmitted audio has a hole there"),
            "silence in an empty ring alone is a hole"
        );
        let silent = OverStats { silence_at_limit: 2, ..OverStats::default() };
        assert!(over_loss_line(&OverReport { stats: silent, left: 0 }).unwrap().ends_with("2 request(s) answered with silence at the 100 ms limit; the transmitted audio has a hole there"));
        let none = over_line(&OverReport { stats: OverStats::default(), left: 0 });
        assert!(none.starts_with("TX ring, previous over: - ms ready") && none.ends_with("first requests at - ms, held 0 request(s) up to 0 ms, 0 answered with silence at the 100 ms limit, 0 dropped at TRX off, no reserve"));
    }

    /// A second frame only when the ring stood below two frames and the jitter
    /// buffer holds more than its target; never without a reader (build 193).
    #[test]
    fn a_second_frame_only_from_the_excess_and_only_for_a_low_ring() {
        assert!(pull_extra_for_ring_below(TX_RING_LOW, Some(0), 5, 4));
        assert!(pull_extra_for_ring_below(TX_RING_LOW, Some(TX_RING_LOW - 1), 5, 4));
        assert!(!pull_extra_for_ring_below(TX_RING_LOW, Some(TX_RING_LOW), 5, 4), "two frames stand there: enough");
        assert!(!pull_extra_for_ring_below(TX_RING_LOW, Some(0), 4, 4), "the cushion stays");
        assert!(!pull_extra_for_ring_below(TX_RING_LOW, Some(0), 0, 3));
        assert!(!pull_extra_for_ring_below(TX_RING_LOW, None, 9, 3), "no reader");
        // Thetis's tick reads its ring once and hands it, with `TX_RING_LOW`,
        // to the one playout step (build 288); that step pulls at most twice
        // and counts the second. A PTT-only packet does not leave its loop
        // with `continue` (that would pull again without the bound).
        let net = include_str!("network.rs");
        assert_eq!(net.matches("let ring_at_tick = self.ptt.lock().await.tx_ring_level();").count(), 1);
        assert_eq!(net.matches("let ring = ring_at_tick.map(|level| (level as u64, crate::tci::TX_RING_LOW as u64));").count(), 1);
        assert_eq!(net.matches("crate::tx_recover::play_tick(&mut jitter_buf, &mut opus_decoder, &mut thetis_tx_loss, &mut pause_trim, Instant::now(), ring);").count(), 1);
        assert_eq!(net.matches("count_extra()").count(), 0, "the step counts it, not the loop");
        let step = include_str!("tx_recover.rs");
        let step = &step[step.find("pub fn play_tick(").unwrap()..step.find("pub async fn radio_tx_task(").unwrap()];
        assert_eq!(step.matches("for pull in 0..2 {").count(), 1);
        assert_eq!(step.matches("loss.count_extra();").count(), 1);
        assert!(step.contains("crate::tci::pull_extra_for_ring_below(lead as usize, Some(level as usize), jitter.depth(), jitter.target_depth())"));
        // And the level reaches the tick: the reader's ring publishes into the
        // connection's level, and the controller hands it on
        // (a reader on `TxRing::new()` left the level at 0 and pulled twice on
        // every excess, unbounded; a connection without the level switched the
        // repair off - both stayed green).
        let src = include_str!("tci.rs");
        let body = &sdr_remote_core::source_text::production_code(src);
        assert_eq!(body.matches("self.tx_ring_level = Some(tx_ring_level.clone());").count(), 1);
        assert_eq!(body.matches("let mut tx_ring = TxRing::with_level(tx_ring_level);").count(), 1);
        assert!(!body.contains("let mut tx_ring = TxRing::new();"));
        assert_eq!(include_str!("ptt.rs").matches("self.tci.tx_ring_level()").count(), 1);
        // The lead reaches the reader's ring: set from who the radio software is,
        // read every turn of the reader, and gone with the reader. Pinned with
        // the line next to each, so a move stays visible: the store after the
        // identity is applied (before it, the lead runs one `Identity` behind),
        // and the lead set before the TRX-off count is read.
        assert_eq!(body.matches("self.tx_lead = Some(tx_lead.clone());").count(), 1);
        assert_eq!(body.matches("lead.store(tx_lead_samples(self.sdr_identity.is_hpsdr_rs()), Ordering::Relaxed);").count(), 1);
        assert_eq!(
            body.matches(
                "self.sdr_identity.apply(line);
                info!(\"TCI: radio software: {}\", self.sdr_identity.line());
                if let Some(lead) = &self.tx_lead {
                    lead.store(tx_lead_samples(self.sdr_identity.is_hpsdr_rs()), Ordering::Relaxed);"
            ).count(),
            1
        );
        assert_eq!(body.matches("tx_ring.set_lead(tx_lead.load(Ordering::Relaxed));").count(), 1);
        assert_eq!(
            body.matches(
                "        tx_ring.set_lead(tx_lead.load(Ordering::Relaxed));
        tx_ring.note_trx_off(tx_off_count.load(Ordering::Relaxed));"
            ).count(),
            1
        );
        assert_eq!(body.matches("self.tx_lead = None;").count(), 1);
        // A new over, and only a new over, arms the reserve again (in every
        // feed it rearmed mid-over and held requests back at a low ring).
        assert_eq!(body.matches("self.primed = false;").count(), 2, "a new over and a TRX off");
        assert_eq!(
            body.matches(
                "        if new_over {
            // Old by definition: it belongs to the previous over.
            self.ring.clear();
            self.over = OverStats::default();
            self.primed = false;
            self.over.lead_wanted = self.lead;"
            ).count(),
            1
        );
    }

    /// The ceiling of the reserve: the first request of an over waits at most
    /// `lead_hold`, and hpsdr-rs asks again after 500 ms without an answer.
    #[test]
    fn the_reserve_waits_well_under_the_point_where_hpsdr_rs_asks_again() {
        let mut r = TxRing::new();
        r.set_lead(tx_lead_samples(true));
        assert!(r.lead_hold() < Duration::from_millis(300), "{:?}", r.lead_hold());
        assert_eq!(r.lead_hold(), Duration::from_millis(230));
    }

    /// hpsdr-rs asks from its MOX on, before the client's first audio is here:
    /// the over that audio starts counts from the oldest waiting request, and
    /// says the reserve stood there (the field log of build 10 said "no answer"
    /// in most overs). An over that answers nothing says so.
    #[test]
    fn requests_before_the_first_audio_belong_to_the_over_it_starts() {
        let ask = |at| Waiting { n: 480, at, sample_rate: 48_000, format: 3, channels: 2 };
        let ms = |t: Instant, n: u64| t + Duration::from_millis(n);
        let t0 = Instant::now();
        let mut r = TxRing::new();
        r.set_lead(tx_lead_samples(true));
        // A previous over, then its TRX off.
        r.feed(&[0.1; 960], t0);
        r.note_trx_off(1);
        // The next MOX: three requests, the audio 40 ms after the first.
        let t1 = ms(t0, 2_000);
        for i in 0..3 {
            assert!(r.request(ask(ms(t1, 10 * i))).is_empty());
        }
        r.feed(&[0.2; 960], ms(t1, 40)).expect("the audio starts a new over");
        assert_eq!(r.over.lead_wanted, 130 * 48, "the reserve, from the over's start");
        assert_eq!((r.over.first_ready, r.over.first_request_at), (Some(0), Some(t1)));
        for i in 1..7 {
            r.feed(&[0.2; 960], ms(t1, 40 + 20 * i));
        }
        let a = r.answer_ready(ms(t1, 160));
        assert_eq!(a.len(), 3, "all that wait, once the reserve stands");
        assert!(a.iter().all(|(_, audio)| audio.iter().all(|&s| s == 0.2)));
        assert_eq!(r.request(ask(ms(t1, 170))).len(), 1);
        assert_eq!(r.over.first_requests_seen, 1, "the request after it, timed from the oldest");
        assert_eq!(r.over.first_requests[0], 170);
        let rep = r.feed(&[0.3; 960], ms(t1, 2_000)).unwrap();
        assert_eq!((rep.stats.primed_after_ms, rep.stats.lead_given_up), (Some(160), false));
        assert!(over_line(&rep).ends_with(", reserve of 130 ms there after 160 ms"), "{}", over_line(&rep));
        // An over whose requests a TRX off took before the reserve stood.
        r.request(ask(ms(t1, 2_010)));
        r.note_trx_off(2);
        let rep = r.feed(&[0.4; 960], ms(t1, 4_000)).unwrap();
        assert!(over_line(&rep).ends_with(", reserve of 130 ms, nothing answered"), "{}", over_line(&rep));
        // Thetis: no reserve, from the over's start too.
        let mut thetis = TxRing::new();
        thetis.feed(&[0.1; 960], t0);
        let rep = thetis.feed(&[0.1; 960], ms(t0, 1_000)).unwrap();
        assert!(over_line(&rep).ends_with(", no reserve"));
    }

    /// A TX audio request is answered only while a ThetisLink client holds the
    /// PTT: hpsdr-rs keyed on its own asks too, and in its Auto source any
    /// answer, silence too, takes the place of its own microphone (field test
    /// 2026-11-26: about half its chunks silent with a local headset).
    #[test]
    fn a_request_is_answered_only_while_a_client_of_ours_keys() {
        let src = include_str!("tci.rs");
        let body = &sdr_remote_core::source_text::production_code(src);
        // One writer, the PTT's own: before anything else in `set_tx_active`.
        assert_eq!(body.matches("tx_keyed_here.store(").count(), 1);
        assert_eq!(
            body.matches(
                "    pub fn set_tx_active(&mut self, active: bool) {
        self.tx_keyed_here.store(active, Ordering::Relaxed);"
            ).count(),
            1
        );
        // The reader gets the connection's flag, and asks it before a request
        // reaches the ring.
        assert_eq!(body.matches("self.tx_keyed_here.clone(),").count(), 1);
        // It starts unset: a connection made during a local over does not answer.
        assert_eq!(body.matches("tx_keyed_here: Arc::new(AtomicBool::new(false)),").count(), 1);
        // The gate, its count and its way out as one block: without the
        // `continue` the request reaches the ring and is answered after all.
        let gate = body
            .find(
                "                        if !tx_keyed_here.load(Ordering::Relaxed) {
                            if unkeyed_asks.ask(chrono_said_at.is_some()) {
                                dev_info!(\"TCI TX_CHRONO: the radio software asks for TX audio while no ThetisLink client holds the PTT; not answered, so it keeps its own microphone\");
                            }
                            continue;
                        }",
            )
            .expect("the gate");
        let request = body.find("send_tx_answers(&chrono_bin_tx, tx_ring.request(waiting));").unwrap();
        let chrono = body.find("STREAM_TYPE_TX_CHRONO => {").unwrap();
        assert!(chrono < gate && gate < request, "inside the request's arm, before the ring");
        // And above the line of the first request: below it, `chrono_said_at`
        // would be set for a transmission keyed elsewhere too, and the gate
        // would take every local over for the tail of ours.
        let first = body.find("if chrono_said_at != Some(said_at) {").unwrap();
        assert!(gate < first, "the gate before the line that marks a request of ours");
        assert_eq!(body.matches("tx_keyed_here.load(").count(), 1);
        // Both counts live for the reader, declared before its loop: inside
        // it, they would start over at every message.
        let reader = body.find("async fn tci_reader_task(").unwrap();
        let reader_loop = reader + body[reader..].find("
    loop {
").unwrap();
        for decl in ["let mut chrono_said_at: Option<u64> = None;", "let mut unkeyed_asks = UnkeyedAsks::default();"] {
            let at = body.find(decl).expect(decl);
            assert!(reader < at && at < reader_loop, "{decl} before the reader's loop");
            assert_eq!(body.matches(decl).count(), 1, "{decl} once: a second inside the loop would start over at every message");
        }
        // The counts are said at the radio software's own end of a
        // transmission, in the arm that empties the waiting requests.
        let ended = body
            .find(
                "                                tx_ring.drop_waiting();
                                chrono_said_at = None;
                                let ended = unkeyed_asks.transmission_ended();
                                if let Some(n) = ended.unkeyed {
                                    dev_info!(\"TCI TX_CHRONO: {} request(s) left unanswered in a transmission no ThetisLink client keyed\", n);
                                }
                                if let Some(n) = ended.tail {
                                    dev_info!(\"TCI TX_CHRONO: {} request(s) after an over of our own left unanswered, in its tail\", n);
                                }",
            )
            .expect("the counts at the end");
        let off_arm = body.find("if let TciNotification::Trx { active: false, .. } = notif {").unwrap();
        assert!(off_arm < ended && ended < reader_loop + body[reader_loop..].find("Ok(Message::Binary(data)) =>").unwrap());
        // The PTT sets it on the same side of the TRX command as `tx_active`,
        // and the hard gate clears it with `tx_active`.
        let ptt = include_str!("ptt.rs");
        assert_eq!(
            ptt.matches(
                "        self.tci.set_tx_active(is_tx);
        // TCI: use ,tci source so Thetis takes audio from TCI stream"
            ).count(),
            1
        );
        assert_eq!(
            ptt.matches(
                "                self.ptt_active.store(false, Ordering::Relaxed);
                self.tci.set_tx_active(false);
                self.tci.send(\"TRX:0,false;\").await;"
            ).count(),
            1
        );
    }

    /// The tail of our own over is no transmission keyed elsewhere: the radio
    /// software asks once more after our PTT let go (field 2026-11-26 17:51:31).
    /// That is not said as one, and is counted apart, so the field sees it as a
    /// line. A local over is said once and counted at its end; the next
    /// transmission starts from zero.
    #[test]
    fn only_a_transmission_nothing_was_answered_in_is_said_and_counted() {
        let ended = |unkeyed, tail| UnansweredAtEnd { unkeyed, tail };
        // The tail of a ThetisLink over.
        let mut asks = UnkeyedAsks::default();
        assert!(!asks.ask(true));
        assert!(!asks.ask(true));
        assert_eq!(asks.transmission_ended(), ended(None, Some(2)));
        // A local over: said at the first request, counted at the end.
        assert!(asks.ask(false));
        assert!(!asks.ask(false));
        assert!(!asks.ask(false));
        assert_eq!(asks.transmission_ended(), ended(Some(3), None));
        assert_eq!(asks.transmission_ended(), ended(None, None), "said once");
        // A second local over right after: said again, counted from zero.
        assert!(asks.ask(false));
        assert_eq!(asks.transmission_ended(), ended(Some(1), None));
        // And a ThetisLink over after it: only its tail.
        assert!(!asks.ask(true));
        assert_eq!(asks.transmission_ended(), ended(None, Some(1)));
        assert_eq!(asks.transmission_ended(), ended(None, None));
    }

    /// "TCI TRX" says a state of the radio software that differs from ours,
    /// once until the two agree again: hpsdr-rs repeats its state every second,
    /// and a state that becomes foreign on our side is said too.
    #[test]
    fn the_trx_line_says_a_foreign_state_once() {
        // A local over: TX once, its repeats not, its end not (ours is RX too).
        let mut l = TrxLine::default();
        assert_eq!(l.note(true, false), Some("TX"));
        assert_eq!(l.note(true, false), None, "a repeat");
        assert_eq!(l.note(false, false), None, "the end");
        // A second local over after it: said again.
        assert_eq!(l.note(true, false), Some("TX"));
        assert_eq!(l.note(false, false), None);
        // Our own over and its echo: nothing; then our PTT lets go while the
        // radio software keeps transmitting: TX once, its repeats not.
        assert_eq!(l.note(false, true), Some("RX"), "keyed, the report not there yet");
        assert_eq!(l.note(true, true), None, "the echo");
        assert_eq!(l.note(true, true), None);
        assert_eq!(l.note(true, false), Some("TX"), "we let go and it goes on");
        assert_eq!(l.note(true, false), None);
        assert_eq!(l.note(false, false), None);
        // We key and it reports off without ever reporting on: RX once.
        let mut l = TrxLine::default();
        assert_eq!(l.note(false, true), Some("RX"));
        assert_eq!(l.note(false, true), None, "a repeat");
        // It stops while our PTT holds: RX once.
        let mut l = TrxLine::default();
        assert_eq!(l.note(true, true), None);
        assert_eq!(l.note(false, true), Some("RX"));
        assert_eq!(l.note(false, true), None);
        // The reader passes the state after this report, the line keeps its
        // words and level, and a link-down forgets what it said.
        let src = include_str!("tci.rs");
        let body = &sdr_remote_core::source_text::production_code(src);
        let update = body.find("self.thetis_tx_active = self.thetis_trx_rx.iter().any(|&t| t);").unwrap();
        let line = body
            .find("if let Some(state) = self.trx_line.note(self.thetis_tx_active, self.tx_active) {\n                    info!(\"TCI TRX: {}\", state);")
            .expect("the line");
        assert!(update < line);
        assert_eq!(body.matches("self.trx_line.note(").count(), 1);
        assert_eq!(body.matches("            trx_line: TrxLine::default(),").count(), 1, "a connection starts having said nothing");
        assert_eq!(body.matches("        self.thetis_tx_active = false;\n        self.trx_line = TrxLine::default();").count(), 1);
    }

    /// Silence handed out while the ring is empty counts as a gap only when
    /// more audio follows; the silence after the last audio, ended by a TRX
    /// off, is the over's end and does not count (build 183; the TRX off since
    /// build 280).
    #[test]
    fn padding_counts_as_a_gap_only_when_more_audio_follows() {
        let t0 = Instant::now();
        let mut r = TxRing::new();
        r.feed(&[0.1; 960], t0);
        r.take(960);
        r.take(480); // the ring is empty: 480 samples of silence
        r.take(480);
        // More audio within the over: the 960 padded samples were a gap.
        assert_eq!(r.feed(&[0.1; 960], t0 + Duration::from_millis(100)), None);
        r.take(960);
        // A second gap in the same over adds its own, not the first again.
        r.take(240);
        assert_eq!(r.feed(&[0.1; 960], t0 + Duration::from_millis(150)), None);
        r.take(960);
        r.take(4800); // the end of the over: silence after the last audio
        r.note_trx_off(1);
        let rep = r.feed(&[0.2; 960], t0 + Duration::from_secs(5)).unwrap();
        assert_eq!((rep.stats.padded_mid, rep.stats.short_mid), (960 + 240, 3));
        // The next over starts clean.
        r.take(960);
        r.take(100);
        r.note_trx_off(2);
        let rep = r.feed(&[0.3; 10], t0 + Duration::from_secs(10)).unwrap();
        assert_eq!((rep.stats.padded_mid, rep.stats.short_mid), (0, 0), "only silence after the last audio");
    }

    /// A gap of TX_OVER_GAP or more inside one MOX starts a new over in the
    /// ring, and the silence handed out in it still counts, in the over it
    /// fell in; with a TRX off between it is that over's end (build 280; the
    /// ride of 2026-10-22: ~21 of ~23 s of silence counted nowhere). Both
    /// ways, and twice without a new ring.
    #[test]
    fn silence_in_a_gap_that_splits_the_over_still_counts() {
        let t0 = Instant::now();
        let mut r = TxRing::new();
        r.feed(&[0.1; 960], t0);
        let mut at = t0;
        for (trx_off, pads, expect) in [(0, 3, 3 * 960), (1, 2, 0), (1, 4, 4 * 960), (2, 1, 0)] {
            r.take(960);
            for _ in 0..pads {
                r.take(960); // the ring is empty: Thetis gets silence
            }
            r.note_trx_off(trx_off);
            at += TX_OVER_GAP + Duration::from_millis(100);
            let rep = r.feed(&[0.1; 960], at).expect("the gap starts a new over");
            assert_eq!(
                (rep.stats.padded_mid, rep.stats.short_mid),
                (expect, if expect > 0 { pads as u32 } else { 0 }),
                "{pads} padded request(s), TRX off count {trx_off}"
            );
        }
    }

    /// `take` pads with zeros; a chunk bigger than the ring keeps its newest part
    /// - and ends: run on a thread with a bounded wait, so a
    /// return of the endless trim loop turns this red instead of hanging the
    /// suite (the same lesson as `run_writer_bounded`).
    #[test]
    fn take_pads_and_an_oversize_chunk_keeps_its_newest_part() {
        let t0 = Instant::now();
        let mut r = TxRing::new();
        r.feed(&[0.3; 10], t0);
        let a = r.take(20);
        assert_eq!((a[9], a[10]), (0.3, 0.0));
        let (done_tx, done_rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut r = TxRing::new();
            let mut big = vec![0.5f32; TX_RING_CAPACITY + 100];
            big[TX_RING_CAPACITY + 99] = 0.9; // the newest sample
            big[0] = 0.1; // the oldest, which must go
            r.feed(&big, Instant::now());
            let _ = done_tx.send((r.ring.len(), *r.ring.front().unwrap(), *r.ring.back().unwrap()));
        });
        let (len, front, back) = done_rx.recv_timeout(Duration::from_secs(3)).expect("an oversize chunk must not hang the reader");
        assert_eq!(len, TX_RING_CAPACITY);
        assert_eq!((front, back), (0.5, 0.9), "the newest part is kept");
        // What is pushed out is counted: the cut of an oversize chunk and the
        // oldest samples a full ring gives up (build 185).
        let t0 = Instant::now();
        let mut r = TxRing::new();
        r.feed(&vec![0.1; TX_RING_CAPACITY - 10], t0);
        r.feed(&[0.2; 30], t0);
        assert_eq!(r.over.overflow, 20, "the oldest 20 pushed out");
        r.feed(&vec![0.3; TX_RING_CAPACITY + 5], t0);
        assert_eq!(r.over.overflow, 20 + 5 + TX_RING_CAPACITY, "the cut and the whole ring before it");
    }

    /// The three paths that feed the ring all go through `TxRing`, the one
    /// place that feeds it.
    #[test]
    fn every_tx_audio_path_feeds_the_one_ring() {
        let src = include_str!("tci.rs");
        let body = &sdr_remote_core::source_text::production_code(src);
        let lines: Vec<&str> = body.lines().map(str::trim).collect();
        assert_eq!(lines.iter().filter(|l| **l == "tx_ring.feed_and_report(&samples);").count(), 3);
        assert!(!body.contains("tx_ring.extend("), "no path around the ring");
        assert!(body.contains("TX ring, previous over: {} ms ready at Thetis's first request"));
        assert!(body.contains("info!(\"{}\", over_line(&r));"), "the over line goes out");
    }
}

/// The first report of a transmitter state (TRX, TUNE) for each receiver on one
/// TCI connection (builds 213, 214). Thetis reports both receivers when a
/// client connects. If the first report for a receiver says "on" and this
/// server did not switch it on, it was switched on through a connection that
/// is gone - stock Thetis keeps a TCI client's PTT and TUNE when its connection
/// drops (`StopSocketListener` leaves `console.TCIPTT` and `TUN` set), and the
/// fork clears them only since TL2-6 and TL2-7. Later reports are Thetis's own
/// (footswitch, console) and are not touched; nor is a first report of
/// something this server has on.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
struct FirstReport {
    seen: [bool; 2],
    /// One of the first reports said "on" (build 218).
    first_on: bool,
}

/// The receiver and the state of an outgoing `tune:<r>,<true|false>` command,
/// in any case, as `send` sees it (build 214).
fn tune_command(cmd: &str) -> Option<(usize, bool)> {
    let body = cmd.trim().trim_end_matches(';');
    let (head, args) = body.split_once(':')?;
    if !head.eq_ignore_ascii_case("tune") {
        return None;
    }
    let (receiver, state) = args.split_once(',')?;
    let receiver: usize = receiver.trim().parse().ok().filter(|r| *r < 2)?;
    match state.trim().to_ascii_lowercase().as_str() {
        "true" => Some((receiver, true)),
        "false" => Some((receiver, false)),
        _ => None,
    }
}

/// What this server wants TUNE to be (builds 214-216): set by every
/// `tune:<r>,<bool>` it sends, and cleared when Thetis reports TUNE off. One
/// flag, not one per receiver: Thetis has one `TUN` and ignores the receiver of
/// a `tune:` (`handleTune`), and it reports TUNE on receiver 1 when VFO B
/// transmits with RX2 on, while we always send `tune:0`.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
struct TuneIntent {
    on: bool,
}

impl TuneIntent {
    /// An outgoing command; anything that is not a `tune:` changes nothing.
    fn sent(&mut self, cmd: &str) {
        if let Some((_receiver, on)) = tune_command(cmd) {
            self.on = on;
        }
    }

    /// Thetis reports TUNE off, on whichever receiver.
    fn reported_off(&mut self) {
        self.on = false;
    }

    fn on(&self) -> bool {
        self.on
    }
}

/// One TUNE report from Thetis, without the connection around it (build 217).
/// True when it is a TUNE left behind, to be answered with "off".
///
/// An "off" clears what we asked only when it is not the first report on its
/// receiver: at connect Thetis reports both receivers, 0 then 1, and with VFO B
/// and RX2 that is `tune:0,false` then `tune:1,true` - the snapshot "off" on 0
/// cleared our own TUNE, and the "on" on 1 then read as left behind.
/// A later "off" is Thetis's own (its button, a time-out, a SWR trip).
///
/// When the first reports of both receivers are in and neither said "on", TUNE
/// is off in Thetis, whatever we asked before: Thetis reports
/// both at connect, always (`sendTune(0, ..)` and `sendTune(1, ..)`).
fn tune_report(first: &mut FirstReport, intent: &mut TuneIntent, receiver: u32, active: bool) -> bool {
    let was_first = !first.seen(receiver);
    if !active && !was_first {
        intent.reported_off();
    }
    let left_behind = first.left_behind(receiver, active, intent.on());
    // Only on the report that completes the pair: later reports are covered above.
    if was_first && first.seen(0) && first.seen(1) && !first.first_on {
        intent.reported_off();
    }
    left_behind
}

impl FirstReport {
    /// A report on this receiver came in already on this connection.
    fn seen(&self, receiver: u32) -> bool {
        self.seen.get(receiver as usize).copied().unwrap_or(false)
    }

    /// True when this report is a PTT or TUNE left behind and should be
    /// answered with "off" on its receiver.
    fn left_behind(&mut self, receiver: u32, active: bool, we_transmit: bool) -> bool {
        let Some(seen) = self.seen.get_mut(receiver as usize) else {
            return false;
        };
        let first = !*seen;
        *seen = true;
        self.first_on |= first && active;
        first && active && !we_transmit
    }
}

/// The commands that stop a TX Thetis was already making on a position that
/// became RX-only (build 220). `TRX:<r>,false` on the receiver Thetis named
/// (`TRX:0` would move a VFO-B transmitter to VFO A); in Thetis it only drops a
/// TCI PTT (`TCIPTT = false`), so a MOX by the spacebar, the button or a
/// footswitch goes on - with stock Thetis that stays the warning of 215. A TUNE
/// does stop: `tune:<r>,false` sets `TUN = false`, whoever started it.
fn rx_only_stop_commands(trx_receiver: u32, tune_rx: [bool; 2]) -> Vec<String> {
    let mut cmds = vec![format!("TRX:{},false;", trx_receiver)];
    for (rx, on) in tune_rx.iter().enumerate() {
        if *on {
            cmds.push(format!("tune:{},false;", rx));
        }
    }
    cmds
}

#[cfg(test)]
mod first_trx_tests {
    use super::{tune_command, FirstReport as FirstTrx, TuneIntent};

    /// Only the first report per receiver counts, only "transmitting", and not
    /// while this server transmits; a new connection starts over (build 213).
    #[test]
    fn a_ptt_left_behind_is_the_first_report_saying_transmit_while_we_do_not() {
        let mut f = FirstTrx::default();
        assert!(f.left_behind(0, true, false), "keyed for nobody at connect");
        assert!(!f.left_behind(0, true, false), "a second report is Thetis's own");
        assert!(!f.left_behind(1, false, false), "receiver 1 is not transmitting");
        assert!(!f.left_behind(1, true, false), "receiver 1's first report was already seen");
        let mut f = FirstTrx::default();
        assert!(!f.left_behind(0, true, true), "we hold it ourselves");
        assert!(!f.left_behind(0, true, false), "and it was the first");
        assert!(FirstTrx::default().left_behind(1, true, false), "receiver 1 alone");
        assert!(!FirstTrx::default().left_behind(2, true, false), "no receiver 2");
        // Wired where the loop runs, which no test drives: the check in the TRX
        // arm with this server's own state, the answer on that receiver, and a
        // fresh start on every disconnect.
        let src = include_str!("tci.rs");
        let body = &src[..src.find("#[cfg(test)]\nmod first_trx_tests").unwrap()];
        assert_eq!(
            body.matches("if self.first_trx.left_behind(receiver, active, self.tx_active || self.we_tune.on()) {").count(),
            1
        );
        assert_eq!(body.matches("self.send(&format!(\"TRX:{},false;\", receiver)).await;").count(), 2, "the PTT left behind and the RX-only gate");
        assert_eq!(body.matches("self.first_trx = FirstReport::default();").count(), 1);
    }

    /// A TUNE left behind is the same check, against what this server sent
    /// itself; `send` reads every outgoing `tune:` in any case (build 214).
    #[test]
    fn a_tune_left_behind_is_the_first_report_saying_tune_while_we_did_not_ask() {
        assert_eq!(tune_command("tune:0,true;"), Some((0, true)));
        assert_eq!(tune_command("TUNE:1,false;"), Some((1, false)));
        assert_eq!(tune_command("  Tune:0,TRUE"), Some((0, true)));
        assert_eq!(tune_command("tune:2,true;"), None, "no receiver 2");
        assert_eq!(tune_command("tune:0;"), None, "a query");
        assert_eq!(tune_command("tune_drive:0,50;"), None);
        assert_eq!(tune_command("TRX:0,true,tci;"), None);
        let mut f = FirstTrx::default();
        assert!(f.left_behind(0, true, false), "tuning for nobody at connect");
        assert!(!f.left_behind(0, true, false), "a second report is Thetis's own");
        assert!(!FirstTrx::default().left_behind(0, true, true), "we asked for it");
        // Wired where the loop runs: the record in `send`, the check in the TUNE
        // arm against it, the answer on that receiver, a fresh start on every
        // disconnect - and the RX-only gate on its receiver too.
        // The intent: on, off, and off when Thetis says so - and anything that is
        // not a TUNE leaves it alone ("never record an off" stayed green).
        let mut w = TuneIntent::default();
        w.sent("tune:0,true;");
        assert!(w.on());
        w.sent("TRX:1,false;");
        assert!(w.on(), "not a TUNE");
        w.sent("tune:0,false;");
        assert!(!w.on(), "our own off");
        // One TUN in Thetis: an off reported on receiver 1 (VFO B transmitting
        // with RX2 on) clears what we asked with `tune:0`.
        w.sent("tune:0,true;");
        w.reported_off();
        assert!(!w.on(), "Thetis says it is off");
        let src = include_str!("tci.rs");
        let body = &src[..src.find("#[cfg(test)]\nmod first_trx_tests").unwrap()];
        // An off is recorded before the connection is checked, an on after it.
        let send = &body[body.find("pub async fn send(&mut self, cmd: &str) {").unwrap()..];
        let recorded = send.find("self.we_tune.sent(part);").expect("recorded in send");
        let checked = send.find("if !self.connected {").unwrap();
        assert!(recorded < checked, "an off is recorded also while TCI is gone");
        assert!(send[..recorded].trim_end().ends_with("if let Some((_, false)) = tune_command(part) {"), "the off");
        let on = checked + send[checked..].find("self.we_tune.sent(part);").expect("the on, after the check");
        assert!(send[..on].trim_end().ends_with("if on {"), "the on");
        assert_eq!(body.matches("self.we_tune.sent(part);").count(), 2);
        assert_eq!(body.matches("intent.reported_off();").count(), 2, "only in tune_report");
        assert_eq!(
            body.matches("if tune_report(&mut self.first_tune, &mut self.we_tune, receiver, active) {").count(),
            1
        );
        assert_eq!(body.matches("first.left_behind(receiver, active, intent.on())").count(), 1);
        assert_eq!(
            body.matches("if self.first_trx.left_behind(receiver, active, self.tx_active || self.we_tune.on()) {").count(),
            1
        );
        assert_eq!(body.matches("self.send(&format!(\"tune:{},false;\", receiver)).await;").count(), 1);
        assert_eq!(body.matches("self.first_tune = FirstReport::default();").count(), 1);
        assert_eq!(body.matches("self.send(\"TRX:0,false;\")").count(), 0, "a TRX off on receiver 0 by hand");
        assert_eq!(body.matches("self.send(&format!(\"TRX:{},false;\", receiver)).await;").count(), 2);
    }
}

#[cfg(test)]
mod tune_report_tests {
    use super::{tune_report, FirstReport, TuneIntent};

    /// Our own TUNE survives the snapshot Thetis sends when we connect, with
    /// VFO A and with VFO B, and a later "off" still clears it.
    #[test]
    fn the_connect_snapshot_does_not_clear_our_own_tune() {
        // VFO B with RX2: tune:0,false then tune:1,true.
        let mut first = FirstReport::default();
        let mut intent = TuneIntent::default();
        intent.sent("tune:0,true;");
        assert!(!tune_report(&mut first, &mut intent, 0, false), "nothing to answer");
        assert!(intent.on(), "the snapshot off on 0 is not Thetis turning it off");
        assert!(!tune_report(&mut first, &mut intent, 1, true), "ours, not left behind");
        assert!(intent.on());
        // VFO A: tune:0,true then tune:1,false.
        let mut first = FirstReport::default();
        let mut intent = TuneIntent::default();
        intent.sent("tune:0,true;");
        assert!(!tune_report(&mut first, &mut intent, 0, true), "ours");
        assert!(!tune_report(&mut first, &mut intent, 1, false));
        assert!(intent.on(), "the snapshot off on 1 is not Thetis turning it off");
        // During operation: Thetis turns it off (button, time-out, SWR trip).
        assert!(!tune_report(&mut first, &mut intent, 0, false));
        assert!(!intent.on(), "a later off clears it");
        // A TUNE left behind at connect while we asked nothing: answered.
        let mut first = FirstReport::default();
        let mut intent = TuneIntent::default();
        assert!(!tune_report(&mut first, &mut intent, 0, false));
        assert!(tune_report(&mut first, &mut intent, 1, true), "left behind on receiver 1");
        // A second connection starts over: the first report is a snapshot again.
        let mut intent = TuneIntent::default();
        intent.sent("tune:0,true;");
        let mut first = FirstReport::default();
        assert!(!tune_report(&mut first, &mut intent, 0, false));
        assert!(intent.on(), "second connection, same snapshot rule");
        // Both first reports off: TUNE is off in Thetis - in
        // either order, and only once both are in.
        assert!(!tune_report(&mut first, &mut intent, 1, false));
        assert!(!intent.on(), "both receivers said off at connect");
        let mut intent = TuneIntent::default();
        intent.sent("tune:0,true;");
        let mut first = FirstReport::default();
        assert!(!tune_report(&mut first, &mut intent, 1, false));
        assert!(intent.on(), "one receiver is not both");
        assert!(!tune_report(&mut first, &mut intent, 0, false));
        assert!(!intent.on(), "1 then 0, both off");
        // And after that we switch TUNE on ourselves: Thetis's "on" leaves it on.
        intent.sent("tune:0,true;");
        assert!(!tune_report(&mut first, &mut intent, 0, true), "ours, a later report");
        assert!(intent.on(), "a later on does not clear what we asked");
        // A third connection on the same intent, sent while disconnected.
        intent.sent("tune:0,true;");
        let mut first = FirstReport::default();
        assert!(!tune_report(&mut first, &mut intent, 0, true));
        assert!(!tune_report(&mut first, &mut intent, 1, false));
        assert!(intent.on(), "one of them said on");
    }
}

#[cfg(test)]
mod tune_tests {
    use super::merge_tune;

    /// A TUNE OFF on one receiver does not clear a TUNE ON on the other, in
    /// either order, and an unknown receiver changes nothing.
    #[test]
    fn tune_on_either_receiver_holds_until_both_are_off() {
        let mut rx = [false; 2];
        assert!(!merge_tune(&mut rx, 0, false), "quiet");
        assert!(merge_tune(&mut rx, 1, true), "VFO B tuning");
        assert!(merge_tune(&mut rx, 0, false), "a server TUNE OFF on rx0 does not end it");
        assert!(!merge_tune(&mut rx, 1, false), "until rx1 says so");
        assert!(merge_tune(&mut rx, 0, true), "rx0 tuning");
        assert!(merge_tune(&mut rx, 1, false), "rx1 off does not end it");
        assert!(!merge_tune(&mut rx, 0, false));
        assert!(!merge_tune(&mut rx, 7, true), "a receiver Thetis does not have changes nothing");
        assert_eq!(rx, [false, false]);
    }
}

#[cfg(test)]
mod drop_reason_tests {
    use super::*;

    /// A full queue and a gone loop are told apart in the line (build 151;
    /// the test came with 152).
    #[test]
    fn a_dropped_frame_says_why() {
        let (tx, rx) = mpsc::channel::<u8>(1);
        tx.try_send(1).unwrap();
        assert_eq!(drop_reason(&tx.try_send(2).unwrap_err()), "queue full");
        drop(rx);
        assert_eq!(drop_reason(&tx.try_send(3).unwrap_err()), "the receive loop is gone");
    }

    /// A receiver's first audio message says its size, as `Info` whatever
    /// the size (hpsdr-rs sends one of 2048 before the request takes effect),
    /// with the time the queue holds.
    #[test]
    fn the_first_audio_message_says_its_size() {
        let (level, asked) = rx_audio_size_line("RX1", &RxAudioSize::First(RX_AUDIO_SAMPLES_ASKED), 48_000);
        assert_eq!(level, log::Level::Info);
        assert_eq!(asked, "TCI RX1 audio: 960 samples per message (20 ms), as asked; the queue holds 1280 ms");
        let (level, big) = rx_audio_size_line("RX1", &RxAudioSize::First(2048), 48_000);
        assert_eq!(level, log::Level::Info, "the first message is no warning");
        assert_eq!(big, "TCI RX1 audio: 2048 samples per message (42 ms), not the 960 asked; the queue of 64 holds 2730 ms");
        let (level, line) = rx_audio_size_line("RX2", &RxAudioSize::New(240), 48_000);
        assert_eq!(level, log::Level::Warn, "a new size later, not the one asked");
        assert_eq!(line, "TCI RX2 audio: a new message size, 240 samples (5 ms), not the 960 asked; the queue of 64 holds 320 ms");
        assert_eq!(rx_audio_size_line("RX1", &RxAudioSize::New(960), 48_000).0, log::Level::Info);
        let (level, back) = rx_audio_size_line("RX1", &RxAudioSize::Back, 48_000);
        assert_eq!(level, log::Level::Info);
        assert_eq!(back, "TCI RX1 audio: back to 960 samples per message (20 ms), as asked; the queue holds 1280 ms");
        assert!(rx_audio_size_line("RX1", &RxAudioSize::First(960), 0).1.contains("as asked"), "a rate of 0 does not divide by zero");
    }

    /// Each size once per connection, and a return to the size asked once
    /// after another: a source that alternates says a few lines, not one per
    /// message.
    #[test]
    fn a_source_that_alternates_says_each_size_once() {
        let mut s = RxAudioSizes::default();
        assert_eq!(s.note(2048), Some(RxAudioSize::First(2048)));
        assert_eq!(s.note(960), Some(RxAudioSize::New(960)), "the field: 2048, then 960");
        for _ in 0..500 {
            assert_eq!(s.note(960), None);
        }
        let mut lines = 0;
        for i in 0..1000 {
            if s.note(if i % 2 == 0 { 960 } else { 480 }).is_some() {
                lines += 1;
            }
        }
        assert_eq!(lines, 2, "480 once, back to 960 once, then quiet");
        let mut s = RxAudioSizes::default();
        let lines = (0..1000).filter(|i| s.note(if i % 2 == 0 { 2048 } else { 1024 }).is_some()).count();
        assert_eq!(lines, 2, "two sizes, neither asked: each once");
        // Back to the size asked is said after each time it was left.
        let mut s = RxAudioSizes::default();
        s.note(960);
        assert_eq!(s.note(480), Some(RxAudioSize::New(480)));
        assert_eq!(s.note(960), Some(RxAudioSize::Back));
        assert_eq!(s.note(960), None);
        assert_eq!(s.note(480), None, "a size seen before");
        assert_eq!(s.note(960), None, "said once after the warning");
        assert_eq!(s.note(240), Some(RxAudioSize::New(240)), "another new size: another warning");
        assert_eq!(s.note(960), Some(RxAudioSize::Back), "and the return after it");
        // Many sizes: bounded.
        let mut s = RxAudioSizes::default();
        let lines = (0..10_000).filter(|i| s.note(100 + i).is_some()).count();
        assert_eq!(lines, RX_AUDIO_SIZES_KEPT);
    }

    /// A TX audio chunk refused: the first, every fiftieth, and a change of
    /// reason, with the reason.
    #[test]
    fn a_refused_tx_audio_chunk_says_its_reason_and_a_change_of_it() {
        let (tx, rx) = mpsc::channel::<u8>(1);
        tx.try_send(0).unwrap();
        let full = tx.try_send(1).unwrap_err();
        let (mut n, mut gone) = (0, false);
        let said: Vec<String> = (0..60).filter_map(|_| tx_audio_refused(&mut n, &mut gone, &full)).collect();
        assert_eq!(said, vec!["TX audio to Thetis dropped (queue full): 1 chunk(s) so far".to_string(), "TX audio to Thetis dropped (queue full): 50 chunk(s) so far".to_string()]);
        drop(rx);
        let closed = tx.try_send(1).unwrap_err();
        assert_eq!(tx_audio_refused(&mut n, &mut gone, &closed).as_deref(), Some("TX audio to Thetis dropped (the receive loop is gone): 61 chunk(s) so far"));
        assert_eq!(tx_audio_refused(&mut n, &mut gone, &closed), None);
        assert_eq!(tx_audio_refused(&mut n, &mut gone, &full).as_deref(), Some("TX audio to Thetis dropped (queue full): 63 chunk(s) so far"), "a new connection, full again");
    }

}

#[cfg(test)]
mod ctun_tx_tests {
    use super::TciConnection;

    /// "Transmitting" for the automatic recenter has one definition: our own
    /// PTT, Thetis's TRX, or Tune (build 274, 2026-10-20: Tune
    /// counts too). The end of Tune lets recentering go on, as the end of
    /// a transmission does.
    #[test]
    fn tune_holds_the_recenter_like_transmitting() {
        let mut t = TciConnection::new(None);
        assert!(!t.transmitting_for_ctun());
        t.tune_active = true;
        assert!(t.transmitting_for_ctun(), "Tune is a carrier");
        assert!(!t.detect_ptt_off_transition());
        t.tune_active = false;
        assert!(t.detect_ptt_off_transition(), "the end of Tune");
        assert!(!t.detect_ptt_off_transition(), "once");
        for (ours, trx, tune) in [(true, false, false), (false, true, false), (false, false, true)] {
            let mut t = TciConnection::new(None);
            t.tx_active = ours;
            t.thetis_tx_active = trx;
            t.tune_active = tune;
            assert!(t.transmitting_for_ctun(), "{ours} {trx} {tune}");
        }
        let src = include_str!("tci.rs");
        let src = &src[..src.find("#[cfg(test)]\nmod ctun_tx_tests").unwrap()];
        assert_eq!(src.matches("self.tx_active || self.thetis_on_the_air()").count(), 1, "ours, or Thetis on the air");
        assert_eq!(src.matches(concat!("self.thetis_tx_active", " || self.tune_active")).count(), 1, "spelled out once");
        assert_eq!(src.matches("let any_tx = self.transmitting_for_ctun();").count(), 2, "RX1 and RX2");
        assert_eq!(src.matches("let any_tx_now = self.transmitting_for_ctun();").count(), 1, "the transition");
        // Private since build 276: outside this file nobody can
        // spell "on the air" out of the fields; the compiler keeps it.
        assert_eq!(src.matches(concat!("pub ", "thetis_tx_active: bool")).count(), 0);
        assert_eq!(src.matches(concat!("pub ", "tune_active: bool")).count(), 0);
        assert!(src.contains("    thetis_tx_active: bool,") && src.contains("    tune_active: bool,"));
        // The PA reads both apart, by one reader.
        let mut t = TciConnection::new(None);
        t.thetis_tx_active = true;
        assert_eq!(t.thetis_trx_and_tune(), (true, false));
        t.tune_from_us(1, true);
        assert_eq!(t.thetis_trx_and_tune(), (true, true), "our own Tune, through the same merge");
        t.tune_from_us(0, false);
        assert!(t.tune_active, "an off on receiver 0 leaves receiver 1's Tune");
    }

    /// The RX-only stop keeps a TUNE Thetis reports in view until Thetis says
    /// it is off: our own off does not end it, so the loop asks again every
    /// tick. A TUNE of ours that Thetis never reports ends with our off. Twice,
    /// without a restart.
    #[test]
    fn our_tune_off_does_not_end_a_tune_thetis_reports() {
        use super::TciNotification;
        let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
        let mut t = TciConnection::new(None);
        let (tx, mut rx) = tokio::sync::mpsc::channel::<String>(64);
        t.connected = true;
        t.cmd_tx = Some(tx);
        for pass in 0..2 {
            rt.block_on(t.handle_notification(TciNotification::Tune { receiver: 0, active: true }));
            // (The first report answers a TUNE left behind on its own; not counted.)
            while rx.try_recv().is_ok() {}
            for tick in 0..3 {
                rt.block_on(t.force_thetis_tx_off());
                assert!(t.thetis_on_the_air(), "pass {pass} tick {tick}: Thetis still reports TUNE");
            }
            let sent: Vec<String> = std::iter::from_fn(|| rx.try_recv().ok()).collect();
            assert_eq!(sent.iter().filter(|c| *c == "tune:0,false;").count(), 3, "pass {pass}: asked every tick: {sent:?}");
            rt.block_on(t.handle_notification(TciNotification::Tune { receiver: 0, active: false }));
            assert!(!t.thetis_on_the_air(), "pass {pass}: Thetis says off");
            // Ours, never reported: our off ends it, and the stop includes it.
            rt.block_on(t.send("tune:0,true;"));
            rt.block_on(t.force_thetis_tx_off());
            let sent: Vec<String> = std::iter::from_fn(|| rx.try_recv().ok()).collect();
            assert!(sent.contains(&"tune:0,false;".to_string()), "pass {pass}: {sent:?}");
            assert!(!t.thetis_on_the_air(), "pass {pass}: ours, ended by our off");
            // The first report on a receiver is the connect snapshot: its off
            // is the other receiver of the same TUN and wipes nothing.
            rt.block_on(t.send("tune:0,true;"));
            if pass == 0 {
                rt.block_on(t.handle_notification(TciNotification::Tune { receiver: 1, active: false }));
                assert!(t.thetis_on_the_air(), "pass {pass}: the snapshot off on receiver 1 leaves our TUNE");
            }
            // A later TUNE off Thetis reports, on the other receiver, ends ours too.
            rt.block_on(t.handle_notification(TciNotification::Tune { receiver: 1, active: false }));
            assert!(!t.thetis_on_the_air(), "pass {pass}: Thetis says TUNE is off");
            // And a reported on and off on different receivers (VFO B moved
            // between them): Thetis has one TUN, so off is off.
            rt.block_on(t.handle_notification(TciNotification::Tune { receiver: 1, active: true }));
            rt.block_on(t.handle_notification(TciNotification::Tune { receiver: 0, active: false }));
            assert!(!t.thetis_on_the_air(), "pass {pass}: an off on the other receiver");
            while rx.try_recv().is_ok() {}
        }
    }

    /// A TUNE and a MOX of ours that outlive the link: at the reconnect Thetis
    /// reports both receivers, the carrier on one and "off" on the other. That
    /// off is the snapshot and wipes nothing: the carrier stays on the air, and
    /// the RX-only stop keeps asking. A later off is off. Twice, with a link
    /// that drops in between.
    #[test]
    fn the_connect_snapshot_keeps_a_carrier_on_the_air() {
        use super::TciNotification;
        let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
        let mut t = TciConnection::new(None);
        for pass in 0..2 {
            let (tx, mut rx) = tokio::sync::mpsc::channel::<String>(64);
            t.connected = true;
            t.cmd_tx = Some(tx);
            rt.block_on(t.send("tune:0,true;"));
            t.handle_disconnect();
            let (tx, mut rx2) = tokio::sync::mpsc::channel::<String>(64);
            t.connected = true;
            t.cmd_tx = Some(tx);
            while rx.try_recv().is_ok() {}
            // The connect snapshot, in the order the fork sends it: MOX pair, then TUNE pair.
            rt.block_on(t.handle_notification(TciNotification::Trx { receiver: 0, active: true }));
            rt.block_on(t.handle_notification(TciNotification::Trx { receiver: 1, active: false }));
            rt.block_on(t.handle_notification(TciNotification::Tune { receiver: 0, active: true }));
            rt.block_on(t.handle_notification(TciNotification::Tune { receiver: 1, active: false }));
            assert_eq!(t.thetis_trx_and_tune(), (true, true), "pass {pass}: the snapshot offs wipe nothing");
            while rx2.try_recv().is_ok() {}
            rt.block_on(t.force_thetis_tx_off());
            let sent: Vec<String> = std::iter::from_fn(|| rx2.try_recv().ok()).collect();
            assert!(sent.contains(&"tune:0,false;".to_string()), "pass {pass}: the stop still asks: {sent:?}");
            // Later offs are off, on either receiver.
            rt.block_on(t.handle_notification(TciNotification::Trx { receiver: 1, active: false }));
            rt.block_on(t.handle_notification(TciNotification::Tune { receiver: 1, active: false }));
            assert_eq!(t.thetis_trx_and_tune(), (false, false), "pass {pass}");
            t.handle_disconnect();
        }
    }

    /// A TX keyed at the radio PC: on an RX-only position it is answered with
    /// TRX off and still counts as on the air until Thetis reports the off; on
    /// another position it is left alone, also when the gate is shut for good.
    /// Lifting receive-only goes by the position, not the gate. Twice, without
    /// a restart.
    #[test]
    fn the_radio_pc_is_answered_by_the_position_not_the_gate() {
        use super::TciNotification;
        let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
        let mut t = TciConnection::new(None);
        let (tx, mut rx) = tokio::sync::mpsc::channel::<String>(64);
        t.connected = true;
        t.cmd_tx = Some(tx);
        let gate = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
        let position = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        t.set_tx_blocked_handle(gate.clone());
        t.set_rx_only_position_handle(position.clone());
        // The connect snapshot first (no TX), so what follows is a key at the radio PC.
        rt.block_on(t.handle_notification(TciNotification::Trx { receiver: 0, active: false }));
        rt.block_on(t.handle_notification(TciNotification::Trx { receiver: 1, active: false }));
        while rx.try_recv().is_ok() {}
        for pass in 0..2 {
            // The gate shut for good, an ordinary antenna: the operator keeps transmitting.
            rt.block_on(t.handle_notification(TciNotification::Trx { receiver: 0, active: true }));
            assert!(t.thetis_on_the_air(), "pass {pass}");
            assert!(rx.try_recv().is_err(), "pass {pass}: nothing sent back on an ordinary antenna");
            rt.block_on(t.handle_notification(TciNotification::Trx { receiver: 0, active: false }));
            rt.block_on(t.send("rx_only_ex:false;"));
            assert_eq!(rx.try_recv().as_deref(), Ok("rx_only_ex:false;"), "pass {pass}: receive-only may end");
            // An RX-only position: answered, and on the air until Thetis says off.
            position.store(true, std::sync::atomic::Ordering::Relaxed);
            rt.block_on(t.handle_notification(TciNotification::Trx { receiver: 1, active: true }));
            assert_eq!(rx.try_recv().as_deref(), Ok("TRX:1,false;"), "pass {pass}");
            assert!(t.thetis_on_the_air(), "pass {pass}: a switch that waits sees it");
            rt.block_on(t.handle_notification(TciNotification::Trx { receiver: 1, active: false }));
            assert!(!t.thetis_on_the_air(), "pass {pass}");
            rt.block_on(t.send("rx_only_ex:false;"));
            rt.block_on(t.send("run_cat_ex:ZZTI0;"));
            assert!(rx.try_recv().is_err(), "pass {pass}: receive-only stays on an RX-only position");
            position.store(false, std::sync::atomic::Ordering::Relaxed);
        }
        let src = include_str!("tci.rs");
        let send = &src[src.find("pub async fn send(&mut self, cmd: &str) {").unwrap()..];
        // Up to the bookkeeping: the two checks stand before it.
        let send = &send[..send.find("// The bookkeeping below reads every command of a frame").unwrap()];
        assert!(send.contains("if self.tx_blocked.load(Ordering::Relaxed) && keys_the_transmitter(cmd) {"));
        assert!(send.contains("if self.rx_only_position.load(Ordering::Relaxed) && lifts_receive_only(cmd) {"));
    }

    /// What keys the transmitter, as `send` refuses it while the gate is shut:
    /// TRX, TUNE and the CW key on, CW text, and the same in CAT through
    /// `run_cat_ex`, in either case. What stops a transmission or sets
    /// receive-only goes through. Lifting receive-only is apart
    /// (`lifts_receive_only`, on the position).
    #[test]
    fn what_keys_the_transmitter() {
        use super::keys_the_transmitter as keys;
        use super::lifts_receive_only as lifts;
        for cmd in ["rx_only_ex:false;", "RX_ONLY_EX:false;", "run_cat_ex:ZZTI0;", "run_cat_ex:zzti0;", "rx_only_ex:true;rx_only_ex:false;"] {
            assert!(lifts(cmd) && !keys(cmd), "{cmd}");
        }
        for cmd in ["rx_only_ex:true;", "run_cat_ex:ZZTI1;", "tune:0,true;", ""] {
            assert!(!lifts(cmd), "{cmd}");
        }
        for cmd in [
            "TRX:0,true,tci;", "trx:1,true;", "tune:0,true;", "TUNE:1,true;", "keyer:0,true,120;",
            "cw_msg:0,CQ;", "cw_macros:0,CQ TEST;", "cw_terminal:true;",
            "run_cat_ex:ZZTX1;", "run_cat_ex:zztu1;", "run_cat_ex:ZZKYCQ;", "run_cat_ex:ZZKM1;",
            "run_cat_ex:ZZVE1;",
            // Thetis runs every command of a frame.
            "drive:0,50;tune:0,true;", "vfo:0,0,7073000;TRX:0,true,tci;",
        ] {
            assert!(keys(cmd), "{cmd}");
        }
        for cmd in [
            "TRX:0,false;", "tune:0,false;", "keyer:0,false;", "cw_macros_stop;", "cw_macros_speed:20;",
            "rx_only_ex:true;", "run_cat_ex:ZZTX0;", "run_cat_ex:ZZTU0;", "run_cat_ex:ZZTI1;",
            "run_cat_ex:ZZVE0;", "run_cat_ex:ZZFI;", "vfo:0,0,7073000;", "drive:0,50;", "tune_drive:0,20;",
            "TRX:0,false;tune:0,false;", "",
        ] {
            assert!(!keys(cmd), "{cmd}");
        }
    }

    /// On an RX-only position `send` lets nothing out that keys the
    /// transmitter, whichever path sent it; stopping still goes out. Twice,
    /// without a restart, and open again when the position is left.
    #[test]
    fn an_rx_only_position_lets_nothing_key_the_transmitter() {
        let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
        let mut t = TciConnection::new(None);
        let (tx, mut rx) = tokio::sync::mpsc::channel::<String>(64);
        t.connected = true;
        t.cmd_tx = Some(tx);
        let blocked = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
        t.set_tx_blocked_handle(blocked.clone());
        for pass in 0..2 {
            rt.block_on(t.send("TUNE:0,true;"));
            rt.block_on(t.set_tune(true));
            rt.block_on(t.cw_key(true, None));
            rt.block_on(t.run_cat("ZZTX1"));
            rt.block_on(t.send("TRX:0,true,tci;"));
            assert!(!t.thetis_on_the_air(), "pass {pass}: no TUNE counted");
            rt.block_on(t.send("TRX:0,false;"));
            rt.block_on(t.set_tune(false));
            let mut sent = Vec::new();
            while let Ok(c) = rx.try_recv() {
                sent.push(c);
            }
            assert_eq!(sent, ["TRX:0,false;", "tune:0,false;"], "pass {pass}: only the stops went out");
        }
        blocked.store(false, std::sync::atomic::Ordering::Relaxed);
        rt.block_on(t.set_tune(true));
        assert_eq!(rx.try_recv().as_deref(), Ok("tune:0,true;"), "open again");
        assert!(t.thetis_on_the_air());
        // The gate is the first thing `send` does.
        let src = include_str!("tci.rs");
        let send = &src[src.find("pub async fn send(&mut self, cmd: &str) {").unwrap()..];
        let gate = send.find("if self.tx_blocked.load(Ordering::Relaxed) && keys_the_transmitter(cmd) {").unwrap();
        assert!(
            send[..gate].lines().skip(1).all(|l| l.trim().is_empty() || l.trim().starts_with("//")),
            "nothing in send comes before the gate"
        );
    }

    /// A report whose answer the writer could not take ends the connection,
    /// and nothing of it, or of what is queued behind it, is kept.
    #[test]
    fn a_report_answered_by_a_failed_send_is_not_kept() {
        use super::TciNotification;
        let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
        let mut t = TciConnection::new(None);
        // A carrier left behind at connect, answered with an off the writer
        // could not take: the send ends the link, and what Thetis reported is
        // not written back over what that cleared. TRX and TUNE, twice.
        for pass in 0..2 {
            for notif in [
                TciNotification::Trx { receiver: 0, active: true },
                TciNotification::Trx { receiver: 1, active: true },
                TciNotification::Tune { receiver: 0, active: true },
                TciNotification::Tune { receiver: 1, active: true },
            ] {
                let (tx, wire) = tokio::sync::mpsc::channel::<String>(16);
                drop(wire);
                t.connected = true;
                t.cmd_tx = Some(tx);
                rt.block_on(t.handle_notification(notif));
                assert!(!t.is_connected(), "pass {pass}: the failed send ended the link");
                assert!(!t.thetis_on_the_air(), "pass {pass}: and the report is not kept");
                assert_eq!((t.tune_rx, t.tune_ours, t.thetis_trx_rx), ([false; 2], [false; 2], [false; 2]),
                    "pass {pass}: nor any receiver's part of it");
                assert_eq!(t.thetis_tx_receiver, 0, "pass {pass}: nor the receiver it named");
            }
        }
        // With the writer there, the same report is answered and kept until
        // Thetis reports the off.
        let (tx, mut wire) = tokio::sync::mpsc::channel::<String>(16);
        t.connected = true;
        t.cmd_tx = Some(tx);
        rt.block_on(t.handle_notification(TciNotification::Trx { receiver: 1, active: true }));
        assert_eq!(wire.try_recv().ok().as_deref(), Some("TRX:1,false;"));
        assert!(t.is_connected() && t.thetis_on_the_air());
        assert_eq!(t.thetis_tx_receiver, 1);
        t.handle_disconnect();
        assert_eq!(t.thetis_tx_receiver, 0, "the receiver goes with its Thetis");
        // Through the poll: the report whose answer fails ends the drain, and
        // the reports queued behind it are not written. Twice.
        for pass in 0..2 {
            let (tx, wire) = tokio::sync::mpsc::channel::<String>(16);
            drop(wire);
            let (ntx, nrx) = tokio::sync::mpsc::channel::<TciNotification>(16);
            ntx.try_send(TciNotification::Tune { receiver: 0, active: true }).unwrap();
            ntx.try_send(TciNotification::Trx { receiver: 1, active: true }).unwrap();
            ntx.try_send(TciNotification::RxVolume { receiver: 0, _sub_rx: 0, db: -6.0 }).unwrap();
            t.connected = true;
            t.cmd_tx = Some(tx);
            t.notify_rx = Some(nrx);
            // Our own PTT on: the TRX behind is then not a carrier left
            // behind, so no answer of its own stops it; only the break does.
            t.tx_active = true;
            rt.block_on(t.poll_and_parse());
            assert!(!t.is_connected(), "pass {pass}");
            assert!(!t.thetis_on_the_air(), "pass {pass}: the TRX behind it is not kept");
            assert_eq!(t.volume_trail[0].settled(std::time::Instant::now() + super::VOLUME_SETTLE * 2), None,
                "pass {pass}: nor the volume behind it");
        }
    }

    /// Every TUNE we send is on the air at once, whichever path sent it: the
    /// app's `set_tune`, and the antenna tuner's raw `TUNE:0,true;`. Nothing
    /// that does not go out counts. Twice, without a restart.
    #[test]
    fn every_tune_we_send_is_on_the_air_at_once() {
        let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
        let mut t = TciConnection::new(None);
        let (tx, mut rx) = tokio::sync::mpsc::channel::<String>(16);
        t.connected = true;
        t.cmd_tx = Some(tx);
        for pass in 0..2 {
            rt.block_on(t.send("TUNE:0,true;"));
            assert!(t.thetis_on_the_air(), "pass {pass}: the tuner's TUNE");
            assert!(t.we_tune.on(), "pass {pass}: and ours, once handed on");
            rt.block_on(t.send("TUNE:0,false;"));
            assert!(!t.thetis_on_the_air(), "pass {pass}: and its end");
            rt.block_on(t.set_tune(true));
            assert!(t.thetis_on_the_air(), "pass {pass}: the app's TUNE");
            rt.block_on(t.set_tune(false));
            assert!(!t.thetis_on_the_air(), "pass {pass}");
            // Each receiver its own: an off on 0 leaves the TUNE on 1.
            rt.block_on(t.send("tune:1,true;"));
            rt.block_on(t.send("tune:0,false;"));
            assert!(t.thetis_on_the_air(), "pass {pass}: receiver 1 keeps its TUNE");
            rt.block_on(t.send("tune:1,false;"));
            assert!(!t.thetis_on_the_air(), "pass {pass}: and its own off ends it");
            // A TUNE inside a frame of more commands counts too, as the gate reads it.
            rt.block_on(t.send("drive:0,50;tune:0,true;"));
            assert!(t.thetis_on_the_air(), "pass {pass}: the second command of a frame");
            rt.block_on(t.send("drive:0,40;tune:0,false;"));
            assert!(!t.thetis_on_the_air(), "pass {pass}");
            while rx.try_recv().is_ok() {}
        }
        while rx.try_recv().is_ok() {}
        t.connected = false;
        rt.block_on(t.send("TUNE:0,true;"));
        assert!(!t.thetis_on_the_air(), "a TUNE that cannot go out is not on the air");
        assert!(!t.we_tune.on(), "nor ours: a TUNE Thetis reports at the reconnect is not taken for it");
        // An off said while TCI is gone still counts (build 217).
        t.connected = true;
        rt.block_on(t.send("tune:0,true;"));
        t.connected = false;
        rt.block_on(t.send("tune:0,false;"));
        assert!(!t.we_tune.on(), "our own off, unsent");
        // An on the writer could not take, while the link still said yes:
        // the send ends the link, and the on is neither ours nor on the air.
        // Twice, on the same connection.
        for pass in 0..2 {
            let (tx, wire) = tokio::sync::mpsc::channel::<String>(16);
            drop(wire);
            t.connected = true;
            t.cmd_tx = Some(tx);
            rt.block_on(t.send("tune:0,true;"));
            assert!(!t.is_connected(), "pass {pass}: the failed send ended the link");
            assert!(!t.we_tune.on(), "pass {pass}: an on that was not handed on is not ours");
            assert!(!t.thetis_on_the_air(), "pass {pass}: nor on the air");
        }
        // One place records it: `send`.
        let src = include_str!("tci.rs");
        let src = &src[..src.find("#[cfg(test)]\nmod ctun_tx_tests").unwrap()];
        assert_eq!(src.matches("self.tune_from_us(").count(), 1);
        assert!(!include_str!("tci_commands.rs").contains("tune_from_us("));
    }
}
