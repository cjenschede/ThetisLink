// SPDX-License-Identifier: GPL-2.0-or-later

//! StockCorner tuner driver via Adafruit MCP2221A breakout (replaces the
//! legacy serial-port RTS/CTS flow).
//!
//! Each physical tuner is a [`TunerInstance`]: it owns one MCP2221A bridge
//! plus a background thread that runs the tune sequence. Up to six instances
//! (`MAX_TUNERS`) live inside a [`Tuners`] collection - JC-4s and JC-3s share an identical
//! control protocol, so the only per-instance difference is the cosmetic
//! `TunerModel` label, the target MCP2221A USB serial and the optional
//! Amplitec-A position the tuner sits behind.
//!
//! Tune-sequence (per instance) - feedback-driven via the GP1 ADC tune-status
//! line, preserving the PA-standby orchestration from the build-48 flow:
//!   0. The yellow line must be at rest before the press. Already below
//!      `threshold - hyst/2` means the tuner is off (it then reads near 0 V)
//!      or busy: no press, no carrier, `TUNER_TIMEOUT`.
//!   1. PA standby (SPE / RF2K) if either is in Operate.
//!   2. GP2 HIGH  - assert start-button and HOLD until the JC-Control
//!                  acknowledges the press (= yellow drops below
//!                  `threshold - hyst/2`). No ACK within 3 s -> `TUNER_TIMEOUT`.
//!   3. GP2 LOW   - release the start-button once the tuner has ACK'd AND
//!                  the press has lasted `min_press_ms` (default 400 ms, counted
//!                  from step 2: right after power-on the JC-Control needs a
//!                  press of about a quarter second).
//!   4. ZZTU1     - Thetis carrier ON, tuner consumes RF to do its job.
//!   5. Wait for the yellow line to go back above `threshold + hyst/2`
//!      (LED off, tune cycle complete). 30 s hard cap. With `min_tune_ms`
//!      set, a return to idle sooner than that after the press is ignored.
//!   6. ZZTU0     - Thetis carrier OFF. The line then settles for
//!                  `SETTLE_MS`; a settled level at or above `tuned_below_v`
//!                  (default 4.5 V) means the tuner did not tune: it rests
//!                  around 5 V before its first real tune and clearly lower
//!                  after one (around 3.3 V on a JC-4s that was measured; the
//!                  level depends on the tuner and the wiring).
//!   7. PA operate restore.
//!
//! Threshold rationale (1 MΩ + 1 MΩ 1:1 divider on the yellow tune-status
//! wire):
//!   - idle yellow around 5 V after power-on, clearly lower after a tune
//!   - tune-LED on yellow ≈ 0 V
//! Operator sets the switch threshold (default 2.25 V) and hysteresis
//! (default 0.50 V) per-tuner via the Status panel.

use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use log::{info, warn};

use crate::config::{TunerConfig, TunerModel};
use crate::mcp2221_debug::{Mcp2221Debug, Status as BridgeStatus};
use crate::rf2k::Rf2k;
use crate::spe_expert::SpeExpert;
use sdr_remote_core::tuner_settings::{TuneFailure, TunerLive, TunerSetting};

#[derive(Clone, Debug)]
pub struct TunerStatus {
    /// 0=Idle, 1=Tuning, 2=DoneOk, 3=Timeout, 4=Aborted
    pub state: u8,
    pub connected: bool,
    /// True if DONE_OK but VFO moved >25 kHz from tuned freq
    /// (network tick sets/clears it).
    pub stale: bool,
    /// Why the last tune ended in Timeout.
    pub failure: Option<TuneFailure>,
    /// Counts the changes of `state`: the delayed reset of one failure leaves a later one alone.
    pub(crate) changes: u64,
    /// The numbered start (`TunerInstance::start_own_carrier`) whose press the tuner took (its
    /// ACK), the last one: a radio's PTT that waits for that start may key
    /// (`crate::amplitec_b::OnClaim::KeyAnswered`). 0: none yet.
    pub acked_start: u64,
    /// The last numbered start that is over: it ran and ended, or it failed before the press, or
    /// it came while another tune ran and was not started. A PTT that waits for it keys at once
    /// (`crate::amplitec_b::OnClaim::KeyFailed`). 0: none yet.
    pub ended_start: u64,
    /// The numbered start that runs now; 0 for a tune with the radio software's carrier.
    pub(crate) running_start: u64,
}

impl TunerStatus {
    /// What a PTT that waits for a numbered start reads of it (`crate::amplitec_b::TuneSeen`).
    pub fn seen(&self) -> crate::amplitec_b::TuneSeen {
        crate::amplitec_b::TuneSeen { acked: self.acked_start, ended: self.ended_start }
    }

    /// A numbered start is over (`ended_start` only grows: a start that was not run can be
    /// told before an older one that runs ends).
    fn start_over(&mut self, start: u64) {
        self.ended_start = self.ended_start.max(start);
    }

    /// The one way the state changes.
    fn change(&mut self, state: u8, failure: Option<TuneFailure>) {
        (self.state, self.failure) = (state, failure);
        self.changes += 1;
    }
}

impl Default for TunerStatus {
    fn default() -> Self {
        Self { state: TUNER_IDLE, connected: false, stale: false, failure: None, changes: 0, acked_start: 0, ended_start: 0, running_start: 0 }
    }
}

pub const TUNER_IDLE: u8 = 0;
pub const TUNER_TUNING: u8 = 1;
pub const TUNER_DONE_OK: u8 = 2;
pub const TUNER_TIMEOUT: u8 = 3;
pub const TUNER_ABORTED: u8 = 4;

/// Hard tune-active-search timeout. If the JC-Control never pulls the yellow
/// line low after asserting GP2, give up after this and report TIMEOUT.
const ACTIVE_SEARCH_TIMEOUT_SECS: u64 = 3;
/// Hard cap on total tune duration; once the LED has been seen ON, the
/// JC-Control should complete within seconds - 30 s is the build-48 number.
const TUNE_COMPLETE_TIMEOUT_SECS: u64 = 30;
/// ADC poll period during the tune sequence.
const ADC_POLL_INTERVAL_MS: u64 = 25;
/// Edge transitions (active/idle) require this many consecutive samples
/// before being believed - single-sample noise rejection on top of the
/// hysteresis window.
const EDGE_CONSECUTIVE: usize = 2;
/// After the idle edge, how long the yellow line gets to settle before its
/// level decides between "tuned" and "not tuned".
const SETTLE_MS: u64 = 300;

#[derive(Debug)]
pub enum TunerCmd {
    /// A tune with the radio software's carrier (`ZZTU1;`), the amplifiers in standby meanwhile.
    StartTune,
    /// A tune with the carrier of the radio that keys itself (a Yaesu on Amplitec port B,
    /// `crate::amplitec_b`): no `ZZTU1;`/`ZZTU0;`, no amplifier touched - they hang on port A.
    /// Numbered (`TunerInstance::start_own_carrier`), so the PTT that waits for it reads the ACK
    /// and the end of this start and of no other.
    StartTuneOwnCarrier(u64),
    AbortTune,
    /// One setting from a client, applied by the tuner's own thread.
    Set(TunerSetting, f32),
}

/// Backwards-compat alias for callers that pre-date multi-tuner support.
/// New code should use [`TunerInstance`] (and [`Tuners`] for the collection).
pub type Jc4sTuner = TunerInstance;

/// A single physical StockCorner tuner driven through one MCP2221A board.
/// Constructed via [`TunerInstance::new`]; held inside [`Tuners`].
///
/// (Renamed from `Jc4sTuner` once JC-3s support landed - the protocol is
/// identical so one struct covers both models. `TunerModel` is just a label.)
pub struct TunerInstance {
    cmd_tx: mpsc::Sender<TunerCmd>,
    /// The number of the last own-carrier start sent.
    starts: std::sync::atomic::AtomicU64,
    status: Arc<Mutex<TunerStatus>>,
    bridge: Arc<Mcp2221Debug>,
    model: TunerModel,
    slot_index: usize,
    label: String,
}

impl TunerInstance {
    /// Open the MCP2221A board (by USB serial - empty string falls back to
    /// "first available board"), spawn the worker thread.
    pub fn new(
        slot_index: usize,
        config: TunerConfig,
        cat_tx: tokio::sync::mpsc::Sender<String>,
        spe: Option<Arc<SpeExpert>>,
        rf2k: Option<Arc<Rf2k>>,
    ) -> Result<Self, String> {
        // Operator-friendly label uses the USB serial (e.g. "JC-4s loop") rather
        // than the cosmetic model enum, because the serial is what the operator
        // actively chose when programming each Adafruit board and is unique
        // per physical tuner.
        let display_name = if config.mcp_serial.is_empty() {
            config.model.label().to_string()
        } else {
            config.mcp_serial.clone()
        };
        let label = format!("Tuner{} ({})", slot_index + 1, display_name);
        let target_serial = if config.mcp_serial.is_empty() {
            None
        } else {
            Some(config.mcp_serial.clone())
        };
        let bridge = Mcp2221Debug::with_target_serial(target_serial);
        // Apply persisted tune-detector thresholds before the first sample
        // is taken so the bridge uses the operator's saved switch level
        // immediately.
        bridge.set_threshold_v(config.threshold_v);
        bridge.set_hysteresis_v(config.hysteresis_v);
        bridge.set_min_press_ms(config.min_press_ms);
        bridge.set_min_tune_ms(config.min_tune_ms);
        bridge.set_tuned_below_v(config.tuned_below_v);
        bridge.reconnect();
        let initial = bridge.snapshot();
        let connected = matches!(initial.status, BridgeStatus::Connected);
        if !connected {
            warn!(
                "{}: MCP2221A not yet connected at init ({:?}). Will retry on tune.",
                label, initial.status
            );
        }

        let (cmd_tx, cmd_rx) = mpsc::channel::<TunerCmd>();
        let status = Arc::new(Mutex::new(TunerStatus {
            state: TUNER_IDLE,
            connected,
            stale: false,
            failure: None,
            changes: 0,
            acked_start: 0,
            ended_start: 0,
            running_start: 0,
        }));

        let status_for_thread = status.clone();
        let bridge_for_thread = bridge.clone();
        let label_for_thread = label.clone();

        std::thread::Builder::new()
            .name(format!("tuner-{}", slot_index + 1))
            .spawn(move || {
                tuner_thread(
                    cmd_rx,
                    status_for_thread,
                    bridge_for_thread,
                    slot_index,
                    cat_tx,
                    spe,
                    rf2k,
                    label_for_thread,
                );
            })
            .map_err(|e| format!("Failed to spawn tuner thread: {}", e))?;

        Ok(Self {
            cmd_tx,
            starts: std::sync::atomic::AtomicU64::new(0),
            status,
            bridge,
            model: config.model,
            slot_index,
            label,
        })
    }

    pub fn send_command(&self, cmd: TunerCmd) {
        let _ = self.cmd_tx.send(cmd);
    }

    /// Start a tune with the carrier of the radio that keys itself, under a new number: the
    /// number, for the PTT that waits for this start (`TunerStatus::seen`).
    pub fn start_own_carrier(&self) -> u64 {
        let start = self.starts.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
        self.send_command(TunerCmd::StartTuneOwnCarrier(start));
        start
    }

    pub fn status(&self) -> TunerStatus {
        self.status.lock().unwrap().clone()
    }

    /// Reset DONE_OK state back to IDLE (e.g. after band change).
    pub fn reset_done(&self) {
        let mut s = self.status.lock().unwrap();
        if s.state == TUNER_DONE_OK {
            s.change(TUNER_IDLE, None);
        }
    }

    /// Set stale flag (VFO moved >25 kHz from tuned freq - driven by network tick).
    pub fn set_stale(&self, stale: bool) {
        self.status.lock().unwrap().stale = stale;
    }

    pub fn model(&self) -> TunerModel {
        self.model
    }

    pub fn slot_index(&self) -> usize {
        self.slot_index
    }

    pub fn label(&self) -> &str {
        &self.label
    }

    /// Underlying MCP2221A bridge - exposed so the UI can render per-tuner
    /// debug info (GP2 toggle / GP1 ADC) without going through the worker
    /// thread.
    pub fn bridge(&self) -> &Arc<Mcp2221Debug> {
        &self.bridge
    }

    /// Set one of the five settings, on the live bridge and in the conf, so
    /// it applies to the next tune and survives a restart. The server screen
    /// calls it; a client's `CMD_TUNE_SET` goes through the tuner's own thread
    /// (`TunerCmd::Set`), so the network loop never waits on the board.
    pub fn apply_setting(&self, setting: TunerSetting, value: f32) {
        apply_setting_to(self.bridge(), self.slot_index(), setting, value);
    }

    /// What the clients see of this tuner: the live yellow wire, the five
    /// settings and the edges, from the bridge's last snapshot. No USB: this
    /// runs in the network loop that carries the PTT safety net, and the board
    /// is read only by the tuner's own thread and the server screen.
    pub fn live(&self) -> TunerLive {
        let mut live = match self.bridge().cached() {
            Some(s) => live_of(&s),
            None => TunerLive {
                slot: 0,
                label: String::new(),
                connected: false,
                yellow_v: None,
                values: [0.0; 5],
                active_edge_v: 0.0,
                idle_edge_v: 0.0,
                edges_clamped: false,
                position: None,
                failure: None,
                in_use: false,
            },
        };
        live.slot = self.slot_index() as u8;
        live.label = self.label().to_string();
        live.failure = failure_shown(&self.status());
        live
    }
}

/// Set one of the five settings on `bridge` and in the conf of `slot`: the
/// one way in, for the server screen and for the tuner's thread.
fn apply_setting_to(bridge: &Mcp2221Debug, slot: usize, setting: TunerSetting, value: f32) {
    let v = setting.clamp(value);
    set_on_bridge(bridge, setting, v);
    // `modify_config`: the load, change and save under one lock, so two
    // writers cannot lose each other's change.
    let mut kept = false;
    crate::config::modify_config(|config| {
        if let Some(t) = config.tuners.get_mut(slot) {
            set_in_conf(t, setting, v);
            kept = true;
        }
    });
    if !kept {
        warn!("Tuner {}: {:?} set to {} but not kept, the conf has no such tuner", slot + 1, setting, v);
    }
}

/// Which knob of the bridge a setting is.
fn set_on_bridge(b: &Mcp2221Debug, setting: TunerSetting, v: f32) {
    match setting {
        TunerSetting::Threshold => b.set_threshold_v(v),
        TunerSetting::Hysteresis => b.set_hysteresis_v(v),
        TunerSetting::MinPress => b.set_min_press_ms(v as u32),
        TunerSetting::MinTune => b.set_min_tune_ms(v as u32),
        TunerSetting::TunedBelow => b.set_tuned_below_v(v),
    }
}

/// Which field of a tuner's conf a setting is.
fn set_in_conf(t: &mut TunerConfig, setting: TunerSetting, v: f32) {
    match setting {
        TunerSetting::Threshold => t.threshold_v = v,
        TunerSetting::Hysteresis => t.hysteresis_v = v,
        TunerSetting::MinPress => t.min_press_ms = v as u32,
        TunerSetting::MinTune => t.min_tune_ms = v as u32,
        TunerSetting::TunedBelow => t.tuned_below_v = v,
    }
}

/// The VFO each tuner slot was on when its last tune completed, for the "stale" check (moved >25 kHz
/// since): a slot each, so two StockCorners never share one remembered frequency.
#[derive(Default)]
pub struct TuneDoneFreqs([u64; crate::config::MAX_TUNERS]);

impl TuneDoneFreqs {
    /// The frequency the tune of `slot` completed on: the frequency (`freq`) of the first tick that sees
    /// it done, forgotten once it is no longer done. 0 while not done, and for a slot beyond the conf's.
    pub fn seen(&mut self, slot: usize, done: bool, freq: u64) -> u64 {
        let Some(kept) = self.0.get_mut(slot) else { return 0 };
        if !done {
            *kept = 0;
        } else if *kept == 0 {
            *kept = freq;
        }
        *kept
    }
}

/// A set of tuner slots, without an allocation: `MAX_TUNERS` slots fit, which the build checks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TuningSlots(u32);

const _: () = assert!(crate::config::MAX_TUNERS <= u32::BITS as usize, "TuningSlots holds a bit per tuner slot");

impl TuningSlots {
    pub fn contains(self, slot: usize) -> bool {
        slot < u32::BITS as usize && self.0 & (1 << slot) != 0
    }

    pub fn is_empty(self) -> bool {
        self.0 == 0
    }
}

impl FromIterator<usize> for TuningSlots {
    fn from_iter<I: IntoIterator<Item = usize>>(slots: I) -> Self {
        TuningSlots(slots.into_iter().filter(|s| *s < u32::BITS as usize).fold(0, |m, s| m | (1 << s)))
    }
}

/// A snapshot as the clients see it (slot and label are the instance's).
fn live_of(s: &crate::mcp2221_debug::DebugSnapshot) -> TunerLive {
    TunerLive {
        slot: 0,
        label: String::new(),
        connected: matches!(s.status, BridgeStatus::Connected),
        yellow_v: s.last_yellow_v,
        values: TunerSetting::ALL.map(|setting| match setting {
            TunerSetting::Threshold => s.threshold_v,
            TunerSetting::Hysteresis => s.hysteresis_v,
            TunerSetting::MinPress => s.min_press_ms as f32,
            TunerSetting::MinTune => s.min_tune_ms as f32,
            TunerSetting::TunedBelow => s.tuned_below_v,
        }),
        active_edge_v: s.threshold_active_v,
        idle_edge_v: s.threshold_idle_v,
        edges_clamped: s.edges_clamped,
        position: None,
        failure: None,
        in_use: false,
    }
}

/// The one in use among `live`, with the reason of the same reading of its state that goes out
/// beside it: a client then never has the state of one with the reason of another.
fn mark_in_use(live: &mut [TunerLive], slot: u8, status: &TunerStatus) {
    for t in live.iter_mut().filter(|t| t.slot == slot) {
        (t.in_use, t.failure) = (true, failure_shown(status));
    }
}

/// The tuner a `CMD_TUNE_SET` names, by its slot, among the slots there are.
pub fn index_of_slot(slots: impl IntoIterator<Item = usize>, slot: u8) -> Option<usize> {
    slots.into_iter().position(|s| s == slot as usize)
}

/// Collection of all enabled tuners (0 to `MAX_TUNERS`). Constructed from
/// `ServerConfig::tuners`; routes the client's Tune button to the right
/// instance based on the active Amplitec-A position.
pub struct Tuners {
    instances: Vec<Arc<TunerInstance>>,
    amplitec_mappings: Vec<Option<u8>>,
}

impl Tuners {
    /// Construct from config. Each enabled slot tries to open its MCP2221A;
    /// failures are logged and the slot is skipped (we don't fail the whole
    /// server start because one tuner is unplugged).
    pub fn new(
        configs: &[TunerConfig],
        cat_tx: tokio::sync::mpsc::Sender<String>,
        spe: Option<Arc<SpeExpert>>,
        rf2k: Option<Arc<Rf2k>>,
    ) -> Self {
        let mut instances = Vec::new();
        let mut amplitec_mappings = Vec::new();
        for (i, cfg) in configs.iter().enumerate() {
            if !cfg.enabled {
                continue;
            }
            match TunerInstance::new(i, cfg.clone(), cat_tx.clone(), spe.clone(), rf2k.clone()) {
                Ok(inst) => {
                    info!(
                        "Tuner{} ({}) ready, MCP serial=\"{}\", amplitec_pos={:?}",
                        i + 1,
                        cfg.model.label(),
                        cfg.mcp_serial,
                        cfg.amplitec_pos
                    );
                    instances.push(Arc::new(inst));
                    amplitec_mappings.push(cfg.amplitec_pos);
                }
                Err(e) => {
                    warn!("Tuner{} init failed: {}", i + 1, e);
                }
            }
        }
        Self { instances, amplitec_mappings }
    }

    pub fn is_empty(&self) -> bool {
        self.instances.is_empty()
    }

    pub fn instances(&self) -> &[Arc<TunerInstance>] {
        &self.instances
    }

    /// The slots of the StockCorners that tune now: each by its `slot_index`, the place of its conf,
    /// not its place in this list (a slot switched off or a board that did not open leaves a gap).
    pub fn tuning_slots(&self) -> TuningSlots {
        self.instances.iter().filter(|t| t.status().state == TUNER_TUNING).map(|t| t.slot_index()).collect()
    }

    /// What the clients see of every tuner, with the antenna of the Amplitec each is on.
    pub fn live(&self) -> Vec<TunerLive> {
        self.instances.iter().zip(&self.amplitec_mappings).map(|(t, at)| TunerLive { position: *at, ..t.live() }).collect()
    }

    /// `live`, for the packet that carries `status`, the state of `in_use`.
    pub fn live_with(&self, in_use: &TunerInstance, status: &TunerStatus) -> Vec<TunerLive> {
        let mut live = self.live();
        mark_in_use(&mut live, in_use.slot_index() as u8, status);
        live
    }

    /// First enabled tuner. Used as the legacy/default reference by code that
    /// pre-dates multi-tuner support (macros, settings UI, single-tuner
    /// status panel). Returns None when no tuner is enabled.
    pub fn primary(&self) -> Option<Arc<TunerInstance>> {
        self.instances.first().cloned()
    }

    /// Find the tuner bound to a specific Amplitec-A position. Used by the
    /// network handler when the user presses Tune: pick the tuner that
    /// physically sits behind the active antenna.
    pub fn for_amplitec_pos(&self, pos: u8) -> Option<Arc<TunerInstance>> {
        for (i, mapping) in self.amplitec_mappings.iter().enumerate() {
            if *mapping == Some(pos) {
                return self.instances.get(i).cloned();
            }
        }
        None
    }
}

// ============================================================================
// Worker thread + tune sequence
// ============================================================================

fn set_state(status: &Arc<Mutex<TunerStatus>>, state: u8) {
    status.lock().unwrap().change(state, None);
}

/// A tune that failed, with the reason the clients show.
fn set_failed(status: &Arc<Mutex<TunerStatus>>, why: TuneFailure) {
    status.lock().unwrap().change(TUNER_TIMEOUT, Some(why));
}

/// The reason goes with the state: past the failure there is none.
fn failure_shown(s: &TunerStatus) -> Option<TuneFailure> {
    s.failure.filter(|_| s.state == TUNER_TIMEOUT)
}

/// Whether an abort came in during a tune. A setting that comes in meanwhile
/// is applied at once, as the server screen does during a tune; it is not lost.
/// A start that comes in meanwhile is not run: a numbered one is told over at
/// once, so the PTT that waits for it does not wait for the tune that runs.
fn check_abort(cmd_rx: &mpsc::Receiver<TunerCmd>, status: &Arc<Mutex<TunerStatus>>, bridge: &Mcp2221Debug, slot_index: usize) -> bool {
    loop {
        match cmd_rx.try_recv() {
            Ok(TunerCmd::AbortTune) => return true,
            Ok(TunerCmd::Set(setting, value)) => apply_setting_to(bridge, slot_index, setting, value),
            Ok(TunerCmd::StartTuneOwnCarrier(start)) => status.lock().unwrap().start_over(start),
            Ok(TunerCmd::StartTune) => {}
            Err(_) => return false,
        }
    }
}

/// Reset state to Idle after 3 s - same heuristic as build-48 so the UI
/// banner clears itself after the user has had a chance to read it.
fn schedule_idle_reset(status: &Arc<Mutex<TunerStatus>>) {
    idle_reset_after(status, Duration::from_secs(3));
}

/// Back to Idle after `delay`, but only when nothing changed since this was
/// scheduled: a refused press followed by a tune that is done within the 3 s
/// keeps its "Tune OK", and one that fails again its own 3 s with its reason.
fn idle_reset_after(status: &Arc<Mutex<TunerStatus>>, delay: Duration) {
    let scheduled = status.lock().unwrap().changes;
    let status = status.clone();
    std::thread::spawn(move || {
        std::thread::sleep(delay);
        let mut s = status.lock().unwrap();
        if s.changes == scheduled && s.state != TUNER_TUNING && s.state != TUNER_IDLE {
            s.change(TUNER_IDLE, None);
        }
    });
}

fn tuner_thread(
    cmd_rx: mpsc::Receiver<TunerCmd>,
    status: Arc<Mutex<TunerStatus>>,
    bridge: Arc<Mcp2221Debug>,
    slot_index: usize,
    cat_tx: tokio::sync::mpsc::Sender<String>,
    spe: Option<Arc<SpeExpert>>,
    rf2k: Option<Arc<Rf2k>>,
    label: String,
) {
    info!("{}: thread started", label);

    // Auto-reconnect throttle: when the USB cable / Adafruit board drops out,
    // retry every `RECONNECT_INTERVAL_SECS` so a re-plug recovers without the
    // operator having to restart the server. Reset to `None` on every successful
    // connection so the next disconnect retries immediately.
    const RECONNECT_INTERVAL_SECS: u64 = 5;
    let mut last_reconnect_at: Option<Instant> = None;

    loop {
        match cmd_rx.recv_timeout(Duration::from_millis(500)) {
            Ok(cmd @ (TunerCmd::StartTune | TunerCmd::StartTuneOwnCarrier(_))) => {
                let start = match cmd {
                    TunerCmd::StartTuneOwnCarrier(start) => start,
                    _ => 0,
                };
                let own_carrier = start > 0;
                status.lock().unwrap().running_start = start;
                // Ensure the bridge is open before driving GP2/GP1; reconnect
                // transparently if the cable was re-plugged since init.
                let snap = bridge.snapshot();
                if !matches!(snap.status, BridgeStatus::Connected) {
                    bridge.reconnect();
                    last_reconnect_at = Some(Instant::now());
                }
                let post = bridge.snapshot();
                if !matches!(post.status, BridgeStatus::Connected) {
                    warn!(
                        "{}: tune requested but MCP2221A not connected ({:?})",
                        label, post.status
                    );
                    status.lock().unwrap().connected = false;
                    set_failed(&status, TuneFailure::NoBoard);
                    schedule_idle_reset(&status);
                    status.lock().unwrap().start_over(start);
                    continue;
                }
                status.lock().unwrap().connected = true;
                run_tune_sequence(&bridge, slot_index, &cmd_rx, &status, &cat_tx, &spe, &rf2k, &label, own_carrier);
                // Over, however it ended: after the state it ended in.
                status.lock().unwrap().start_over(start);
            }
            Ok(TunerCmd::AbortTune) => {
                // Idle abort - nothing to cancel.
            }
            Ok(TunerCmd::Set(setting, value)) => {
                apply_setting_to(&bridge, slot_index, setting, value);
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                // Idle tick: refresh connected flag from the bridge so the UI
                // shows a red dot when the board is unplugged, and attempt a
                // throttled auto-reconnect while we're disconnected.
                let snap = bridge.snapshot();
                let connected = matches!(snap.status, BridgeStatus::Connected);
                {
                    let mut s = status.lock().unwrap();
                    if s.connected != connected {
                        info!("{}: bridge connected={}", label, connected);
                    }
                    s.connected = connected;
                    // A tuner switched off and on again forgets its tune and
                    // rests around 5 V again: a "Tune OK" from before would
                    // then lie.
                    if connected && s.state == TUNER_DONE_OK && snap.tuned_below_v > 0.0 {
                        if let Some(v) = snap.last_yellow_v {
                            if v >= snap.tuned_below_v {
                                info!(
                                    "{}: tune no longer held - yellow at rest {:.2} V, at or above tuned_below {:.2} V",
                                    label, v, snap.tuned_below_v
                                );
                                s.change(TUNER_IDLE, None);
                            }
                        }
                    }
                }
                if connected {
                    last_reconnect_at = None;
                } else {
                    let due = match last_reconnect_at {
                        None => true,
                        Some(t) => t.elapsed() >= Duration::from_secs(RECONNECT_INTERVAL_SECS),
                    };
                    if due {
                        info!(
                            "{}: bridge disconnected; attempting reconnect",
                            label
                        );
                        bridge.reconnect();
                        last_reconnect_at = Some(Instant::now());
                    }
                }
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                info!("{}: command channel closed, stopping", label);
                break;
            }
        }
    }

    // Defensive: make sure GP2 is LOW on exit so the JC-Control does not see
    // a held "start" line during server shutdown.
    bridge.set_gp2(false);
    status.lock().unwrap().connected = false;
    info!("{}: thread stopped", label);
}

/// Drive a full tune-cycle. See module-level docs for the step sequence.
fn run_tune_sequence(
    bridge: &Arc<Mcp2221Debug>,
    slot_index: usize,
    cmd_rx: &mpsc::Receiver<TunerCmd>,
    status: &Arc<Mutex<TunerStatus>>,
    cat_tx: &tokio::sync::mpsc::Sender<String>,
    spe: &Option<Arc<SpeExpert>>,
    rf2k: &Option<Arc<Rf2k>>,
    label: &str,
    own_carrier: bool,
) {
    if own_carrier {
        info!("{}: starting tune sequence with the radio's own carrier (no ZZTU, no amplifier standby)", label);
    } else {
        info!("{}: starting tune sequence", label);
    }
    {
        let mut s = status.lock().unwrap();
        s.change(TUNER_TUNING, None);
    }
    // The radio software's carrier off, where it was ours to give.
    let carrier_off = || {
        if !own_carrier {
            let _ = cat_tx.blocking_send("ZZTU0;".to_string());
        }
    };

    // A tuner without power reads near 0 V, and one that is busy reads low too:
    // the ACK test below would see that at once and key the carrier into a
    // tuner that is not listening (field test, 2026-11-06: 0.05 V, ACK
    // after 0.05 to 0.10 s). Nothing is touched yet, so nothing to restore.
    // Step 0 - the yellow line at rest before the press.
    let before = bridge.snapshot();
    if let Some(raw) = before.last_adc_raw {
        if bridge.is_tune_active(raw) {
            warn!(
                "{}: tuner not ready - yellow at {:.2} V before the press (off or busy); no press, no carrier",
                label,
                Mcp2221Debug::yellow_v(raw)
            );
            set_failed(status, TuneFailure::NotReady);
            schedule_idle_reset(status);
            return;
        }
    }

    // Step 1 - PA(s) to Standby; not for a radio on port B, which they do not hang on.
    let restore_spe = !own_carrier && safe_tune_standby(spe, label);
    let restore_rf2k = !own_carrier && safe_tune_standby_rf2k(rf2k, label);
    if restore_spe || restore_rf2k {
        info!("{}: waiting 500ms for PA settle after standby", label);
        std::thread::sleep(Duration::from_millis(500));
    }

    // Step 2 - GP2 HIGH, HOLD until JC-Control acknowledges the press.
    // Feedback-driven: no fixed 150 ms wait - we keep the start-button
    // asserted for as long as it takes the tuner to register, then react.
    let timing = bridge.snapshot();
    let min_press = Duration::from_millis(u64::from(timing.min_press_ms));
    let min_tune = Duration::from_millis(u64::from(timing.min_tune_ms));
    bridge.set_gp2(true);
    info!(
        "{}: GP2 HIGH (start asserted, holding until ADC ACK; yellow before press={}, min_press={} ms, min_tune={} ms, tuned_below={:.2} V)",
        label,
        timing.last_yellow_v.map(|v| format!("{:.2} V", v)).unwrap_or_else(|| "no sample".to_string()),
        timing.min_press_ms,
        timing.min_tune_ms,
        timing.tuned_below_v
    );

    // Step 2, continued - wait for the tune-active edge while GP2 is still HIGH.
    // No ACK within ACTIVE_SEARCH_TIMEOUT_SECS -> TIMEOUT.
    //
    // Note: snapshot() rate-limits the USB ADC poll to ADC_POLL_MIN_MS (100 ms)
    // while this loop polls every ADC_POLL_INTERVAL_MS (25 ms). To avoid
    // counting the same cached sample multiple times toward EDGE_CONSECUTIVE
    // we dedup on the bridge-internal sample timestamp: a consecutive edge
    // only counts when last_adc_at has advanced since the previous iteration.
    let start = Instant::now();
    let mut consecutive_active = 0usize;
    let mut last_seen_at: Option<Instant> = None;
    loop {
        if check_abort(cmd_rx, status, bridge, slot_index) {
            info!("{}: tune aborted at {:.2}s (waiting for ACK)", label, start.elapsed().as_secs_f32());
            bridge.set_gp2(false);
            set_state(status, TUNER_ABORTED);
            schedule_idle_reset(status);
            if restore_spe { safe_tune_operate(spe, label); }
            if restore_rf2k { safe_tune_operate_rf2k(rf2k, label); }
            return;
        }
        if start.elapsed() > Duration::from_secs(ACTIVE_SEARCH_TIMEOUT_SECS) {
            warn!(
                "{}: ADC never went tune-active while GP2 HIGH for {} s; TIMEOUT",
                label, ACTIVE_SEARCH_TIMEOUT_SECS
            );
            bridge.set_gp2(false);
            set_failed(status, TuneFailure::NoAnswer);
            schedule_idle_reset(status);
            if restore_spe { safe_tune_operate(spe, label); }
            if restore_rf2k { safe_tune_operate_rf2k(rf2k, label); }
            return;
        }
        let snap = bridge.snapshot();
        if let (Some(raw), Some(at)) = (snap.last_adc_raw, snap.last_adc_at) {
            if last_seen_at != Some(at) {
                last_seen_at = Some(at);
                if bridge.is_tune_active(raw) {
                    consecutive_active += 1;
                    if consecutive_active >= EDGE_CONSECUTIVE {
                        info!(
                            "{}: tuner ACK at {:.2}s (raw={})",
                            label,
                            start.elapsed().as_secs_f32(),
                            raw
                        );
                        // A radio's PTT that waits for the press to be taken may key now.
                        let mut s = status.lock().unwrap();
                        s.acked_start = s.acked_start.max(s.running_start);
                        break;
                    }
                } else {
                    consecutive_active = 0;
                }
            }
        }
        std::thread::sleep(Duration::from_millis(ADC_POLL_INTERVAL_MS));
    }

    // Step 3 - Release the start-button now that the tuner has ACK'd, once the
    // press has lasted min_press since GP2 HIGH. The ACK was measured at 0.40 to
    // 0.45 s in (2026-12-27), and where the 100 ms ADC poll falls moves it, so a
    // hold counted from the ACK would give a press of varying length. The hold sleeps in poll-sized
    // steps so an abort still lands within one step.
    while start.elapsed() < min_press {
        if check_abort(cmd_rx, status, bridge, slot_index) {
            info!("{}: tune aborted at {:.2}s (holding to the minimum press)", label, start.elapsed().as_secs_f32());
            bridge.set_gp2(false);
            set_state(status, TUNER_ABORTED);
            schedule_idle_reset(status);
            if restore_spe { safe_tune_operate(spe, label); }
            if restore_rf2k { safe_tune_operate_rf2k(rf2k, label); }
            return;
        }
        std::thread::sleep(Duration::from_millis(ADC_POLL_INTERVAL_MS));
    }
    bridge.set_gp2(false);
    info!(
        "{}: GP2 LOW at {:.2}s (start released after tuner ACK, min press {} ms)",
        label,
        start.elapsed().as_secs_f32(),
        min_press.as_millis()
    );

    // Step 4 - Carrier ON so the tuner has RF to chew on; the radio on B gives its own.
    if own_carrier {
        info!("{}: the radio keys its own carrier; waiting for ADC to return to idle", label);
    } else if cat_tx.blocking_send("ZZTU1;".to_string()).is_err() {
        warn!("{}: failed to send ZZTU1 after ACK, aborting", label);
        set_state(status, TUNER_ABORTED);
        schedule_idle_reset(status);
        if restore_spe { safe_tune_operate(spe, label); }
        if restore_rf2k { safe_tune_operate_rf2k(rf2k, label); }
        return;
    } else {
        info!("{}: tune carrier ON (ZZTU1); waiting for ADC to return to idle", label);
    }

    // Step 5 - wait for tune complete (ADC back above the idle threshold).
    // Same dedup as the ACK wait in step 2: only count a consecutive idle edge when
    // last_adc_at advances, so rate-limited cached samples don't double-count.
    let mut consecutive_idle = 0usize;
    let mut last_seen_at: Option<Instant> = None;
    let mut early_idle_logged = false;
    loop {
        if check_abort(cmd_rx, status, bridge, slot_index) {
            info!("{}: tune aborted at {:.2}s (waiting for idle)", label, start.elapsed().as_secs_f32());
            carrier_off();
            set_state(status, TUNER_ABORTED);
            schedule_idle_reset(status);
            if restore_spe { safe_tune_operate(spe, label); }
            if restore_rf2k { safe_tune_operate_rf2k(rf2k, label); }
            return;
        }
        if start.elapsed() > Duration::from_secs(TUNE_COMPLETE_TIMEOUT_SECS) {
            warn!("{}: tune complete timeout at {} s", label, TUNE_COMPLETE_TIMEOUT_SECS);
            carrier_off();
            set_failed(status, TuneFailure::TooLong);
            schedule_idle_reset(status);
            if restore_spe { safe_tune_operate(spe, label); }
            if restore_rf2k { safe_tune_operate_rf2k(rf2k, label); }
            return;
        }
        let snap = bridge.snapshot();
        if let (Some(raw), Some(at)) = (snap.last_adc_raw, snap.last_adc_at) {
            if last_seen_at != Some(at) {
                last_seen_at = Some(at);
                if bridge.is_tune_idle(raw) && start.elapsed() < min_tune {
                    // Too soon after the press to be a finished tune: keep waiting.
                    if !early_idle_logged {
                        info!(
                            "{}: idle at {:.2}s ignored (raw={}, before min_tune {} ms)",
                            label,
                            start.elapsed().as_secs_f32(),
                            raw,
                            min_tune.as_millis()
                        );
                        early_idle_logged = true;
                    }
                    consecutive_idle = 0;
                } else if bridge.is_tune_idle(raw) {
                    consecutive_idle += 1;
                    if consecutive_idle >= EDGE_CONSECUTIVE {
                        info!("{}: tune COMPLETE at {:.2}s (raw={})", label, start.elapsed().as_secs_f32(), raw);
                        carrier_off();
                        // With the radio's own carrier it may still be on while the line settles.
                        let settled = settled_yellow_v(bridge, raw);
                        if own_carrier {
                            info!("{}: yellow settled at {:.2} V with the radio's own carrier (it may still be on)", label, settled);
                        }
                        if timing.tuned_below_v > 0.0 && settled >= timing.tuned_below_v {
                            warn!(
                                "{}: NOT tuned - yellow settled at {:.2} V, at or above tuned_below {:.2} V",
                                label, settled, timing.tuned_below_v
                            );
                            set_failed(status, TuneFailure::NotTuned);
                            schedule_idle_reset(status);
                        } else {
                            info!("{}: tuned - yellow settled at {:.2} V", label, settled);
                            set_state(status, TUNER_DONE_OK);
                        }
                        if restore_spe { safe_tune_operate(spe, label); }
                        if restore_rf2k { safe_tune_operate_rf2k(rf2k, label); }
                        return;
                    }
                } else {
                    consecutive_idle = 0;
                }
            }
        }
        std::thread::sleep(Duration::from_millis(ADC_POLL_INTERVAL_MS));
    }
}

/// Yellow-wire level after `SETTLE_MS`: the last fresh sample in that window,
/// or the idle-edge sample when no fresh one came.
fn settled_yellow_v(bridge: &Arc<Mcp2221Debug>, edge_raw: u16) -> f32 {
    let until = Instant::now() + Duration::from_millis(SETTLE_MS);
    let mut raw = edge_raw;
    while Instant::now() < until {
        std::thread::sleep(Duration::from_millis(ADC_POLL_INTERVAL_MS));
        if let Some(r) = bridge.snapshot().last_adc_raw {
            raw = r;
        }
    }
    Mcp2221Debug::yellow_v(raw)
}

// ============================================================================
// PA orchestration - semantics preserved from the build-48 serial-port flow.
// ============================================================================

fn safe_tune_standby(spe: &Option<Arc<SpeExpert>>, label: &str) -> bool {
    let spe_ref = match spe { Some(s) => s, None => return false };
    let st = spe_ref.status();
    if st.state != 2 {
        info!("{}: safe tune: SPE PA state={}, skipping standby", label, st.state);
        return false;
    }
    info!("{}: safe tune: SPE PA in Operate, sending Standby", label);
    spe_ref.send_command(crate::spe_expert::SpeCmd::ToggleOperate);
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        std::thread::sleep(Duration::from_millis(200));
        let st = spe_ref.status();
        if st.state <= 1 {
            info!("{}: safe tune: SPE PA in Standby (state={})", label, st.state);
            return true;
        }
        if Instant::now() > deadline {
            warn!("{}: safe tune: timeout waiting for SPE Standby (state={}), tuning anyway", label, st.state);
            return true;
        }
    }
}

fn safe_tune_standby_rf2k(rf2k: &Option<Arc<Rf2k>>, label: &str) -> bool {
    let rf = match rf2k { Some(r) => r, None => return false };
    let st = rf.status();
    if !st.operate {
        info!("{}: safe tune: RF2K-S not in Operate, skipping", label);
        return false;
    }
    info!("{}: safe tune: RF2K-S in Operate, sending Standby", label);
    rf.send_command(crate::rf2k::Rf2kCmd::SetOperate(false));
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        std::thread::sleep(Duration::from_millis(200));
        let st = rf.status();
        if !st.operate {
            info!("{}: safe tune: RF2K-S in Standby", label);
            return true;
        }
        if Instant::now() > deadline {
            warn!("{}: safe tune: timeout waiting for RF2K-S Standby, tuning anyway", label);
            return true;
        }
    }
}

fn safe_tune_operate(spe: &Option<Arc<SpeExpert>>, label: &str) {
    let spe_ref = match spe { Some(s) => s, None => return };
    info!("{}: safe tune: waiting 2s before restoring SPE PA to Operate", label);
    std::thread::sleep(Duration::from_secs(2));
    let st = spe_ref.status();
    if st.state == 2 {
        info!("{}: safe tune: SPE PA already in Operate", label);
        return;
    }
    info!("{}: safe tune: sending SPE Operate command", label);
    spe_ref.send_command(crate::spe_expert::SpeCmd::ToggleOperate);
    let deadline = Instant::now() + Duration::from_secs(8);
    loop {
        std::thread::sleep(Duration::from_millis(300));
        let st = spe_ref.status();
        if st.state == 2 {
            info!("{}: safe tune: SPE PA restored to Operate", label);
            return;
        }
        if Instant::now() > deadline {
            warn!("{}: safe tune: timeout waiting for SPE Operate, sending command again", label);
            spe_ref.send_command(crate::spe_expert::SpeCmd::ToggleOperate);
            std::thread::sleep(Duration::from_secs(2));
            let st = spe_ref.status();
            if st.state == 2 {
                info!("{}: safe tune: SPE PA restored to Operate on retry", label);
            } else {
                warn!("{}: safe tune: SPE PA still state={} after retry, giving up", label, st.state);
            }
            return;
        }
    }
}

fn safe_tune_operate_rf2k(rf2k: &Option<Arc<Rf2k>>, label: &str) {
    let rf = match rf2k { Some(r) => r, None => return };
    info!("{}: safe tune: waiting 2s before restoring RF2K-S to Operate", label);
    std::thread::sleep(Duration::from_secs(2));
    let st = rf.status();
    if st.operate {
        info!("{}: safe tune: RF2K-S already in Operate", label);
        return;
    }
    info!("{}: safe tune: sending RF2K-S Operate command", label);
    rf.send_command(crate::rf2k::Rf2kCmd::SetOperate(true));
    let deadline = Instant::now() + Duration::from_secs(8);
    loop {
        std::thread::sleep(Duration::from_millis(300));
        let st = rf.status();
        if st.operate {
            info!("{}: safe tune: RF2K-S restored to Operate", label);
            return;
        }
        if Instant::now() > deadline {
            warn!("{}: safe tune: timeout waiting for RF2K-S Operate, retrying once", label);
            rf.send_command(crate::rf2k::Rf2kCmd::SetOperate(true));
            std::thread::sleep(Duration::from_secs(2));
            let st = rf.status();
            if st.operate {
                info!("{}: safe tune: RF2K-S restored to Operate on retry", label);
            } else {
                warn!("{}: safe tune: RF2K-S still in Standby after retry, giving up", label);
            }
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn status_in(state: u8) -> Arc<Mutex<TunerStatus>> {
        Arc::new(Mutex::new(TunerStatus { state, ..TunerStatus { connected: true, ..TunerStatus::default() } }))
    }

    /// A Timeout goes back to Idle after the delay.
    #[test]
    fn a_timeout_goes_back_to_idle() {
        let status = status_in(TUNER_TIMEOUT);
        idle_reset_after(&status, Duration::from_millis(20));
        std::thread::sleep(Duration::from_millis(150));
        assert_eq!(status.lock().unwrap().state, TUNER_IDLE);
    }

    /// The reason is there with the failure and goes with it, and the next failure has its own.
    #[test]
    fn the_reason_of_a_failed_tune_goes_with_it() {
        let status = status_in(TUNER_IDLE);
        for why in TuneFailure::ALL {
            set_state(&status, TUNER_TUNING);
            assert_eq!(failure_shown(&status.lock().unwrap()), None);
            set_failed(&status, why);
            assert_eq!(failure_shown(&status.lock().unwrap()), Some(why));
            for state in [TUNER_IDLE, TUNER_TUNING, TUNER_DONE_OK, TUNER_ABORTED] {
                set_state(&status, state);
                assert_eq!(failure_shown(&status.lock().unwrap()), None, "{why:?}, {state}");
            }
        }
        // Every way a tune fails says which it is.
        let here = include_str!("tuner.rs").split("#[cfg(test)]").next().unwrap();
        assert!(!here.contains("TUNER_TIMEOUT);"), "a failure without its reason");
        assert_eq!(here.matches("live.failure = failure_shown(&self.status());").count(), 1, "and the clients get it");
        // Each at its own step, known by the line that step writes.
        for (why, line) in [
            ("NoBoard", "tune requested but MCP2221A not connected"),
            ("NotReady", "tuner not ready - yellow"),
            ("NoAnswer", "ADC never went tune-active"),
            ("TooLong", "tune complete timeout"),
            ("NotTuned", "NOT tuned - yellow settled"),
        ] {
            let said = format!("TuneFailure::{why})");
            assert_eq!(here.matches(&said).count(), 1, "{why}");
            let before = &here[..here.find(&said).unwrap()];
            let step = &before[before.rfind("warn!(").expect("a failure writes a line")..];
            assert!(step.contains(line), "{why} is not the reason of: {step}");
        }
        // The state changes in one way, which counts it.
        assert!(!here.contains(".state = "), "a change that is not counted");
    }

    /// A tune with the radio's own carrier (a Yaesu on Amplitec port B) gives no carrier of the
    /// radio software and touches no amplifier: every `ZZTU` and every standby is behind
    /// `own_carrier`, and the ACK is told to the PTT that waits for it.
    #[test]
    fn a_tune_with_the_radio_s_own_carrier_keys_nothing_of_ours() {
        let here = include_str!("tuner.rs").split("#[cfg(test)]").next().unwrap();
        let seq = &here[here.find("fn run_tune_sequence(").unwrap()..here.find("fn settled_yellow_v(").unwrap()];
        assert_eq!(seq.matches("blocking_send(").count(), 2, "ZZTU1 once, ZZTU0 once");
        assert_eq!(seq.matches("        if !own_carrier {\n            let _ = cat_tx.blocking_send(\"ZZTU0;\".to_string());").count(), 1, "ZZTU0 only for our carrier");
        assert_eq!(seq.matches("    if own_carrier {\n        info!(\"{}: the radio keys its own carrier; waiting for ADC to return to idle\", label);\n    } else if cat_tx.blocking_send(\"ZZTU1;\".to_string()).is_err() {").count(), 1, "ZZTU1 only for our carrier");
        assert_eq!(seq.matches("carrier_off();").count(), 3, "abort, too long, complete");
        assert_eq!(seq.matches("safe_tune_standby").count(), 2);
        for standby in ["let restore_spe = !own_carrier && safe_tune_standby(spe, label);", "let restore_rf2k = !own_carrier && safe_tune_standby_rf2k(rf2k, label);"] {
            assert_eq!(seq.matches(standby).count(), 1, "{standby}");
        }
        assert_eq!(seq.matches("s.acked_start = s.acked_start.max(s.running_start);").count(), 1, "the ACK is told, for its start");
        // The own carrier is the numbered start, and the one call passes it as it is.
        assert_eq!(here.matches("let own_carrier = start > 0;").count(), 1);
        assert_eq!(here.matches("status.lock().unwrap().running_start = start;").count(), 1, "the start that runs is told");
        assert_eq!(here.matches("TunerCmd::StartTuneOwnCarrier(start) => start,\n                    _ => 0,").count(), 1);
        assert_eq!(here.matches("&label, own_carrier);").count(), 1, "and the one call passes it as it is");
        // Every start that is over says so: after the run, after no board, and one not run.
        assert_eq!(here.matches(".start_over(start)").count(), 3);
        assert_eq!(here.matches("Ok(TunerCmd::StartTuneOwnCarrier(start)) => status.lock().unwrap().start_over(start),").count(), 1);
    }

    /// A numbered start: its ACK and its end are read for it and for no other, and a start told
    /// over before an older one ends keeps its number.
    #[test]
    fn a_numbered_start_is_read_for_itself() {
        let mut s = TunerStatus::default();
        assert_eq!(s.seen(), crate::amplitec_b::TuneSeen { acked: 0, ended: 0 });
        s.running_start = 3;
        s.acked_start = s.acked_start.max(s.running_start);
        s.start_over(4);
        s.start_over(3);
        assert_eq!(s.seen(), crate::amplitec_b::TuneSeen { acked: 3, ended: 4 });
    }

    /// A tune that fails twice within the delay keeps its second reason for the whole delay, and it
    /// goes after it. Twice, the second time with the same reason again.
    #[test]
    fn a_second_failure_keeps_its_own_time() {
        let status = status_in(TUNER_IDLE);
        for second in [TuneFailure::TooLong, TuneFailure::NotReady] {
            set_failed(&status, TuneFailure::NotReady);
            idle_reset_after(&status, Duration::from_millis(200));
            std::thread::sleep(Duration::from_millis(100));
            set_state(&status, TUNER_TUNING);
            set_failed(&status, second);
            idle_reset_after(&status, Duration::from_millis(600));
            std::thread::sleep(Duration::from_millis(250));
            assert_eq!(failure_shown(&status.lock().unwrap()), Some(second), "wiped by the reset of the first");
            std::thread::sleep(Duration::from_millis(900));
            let s = status.lock().unwrap();
            assert_eq!((s.state, failure_shown(&s)), (TUNER_IDLE, None));
        }
    }

    /// A refused press (Timeout) followed by a tune that is done within the
    /// delay: the reset of the refusal leaves the new "Tune OK" alone.
    #[test]
    fn a_later_tune_ok_is_not_wiped_by_an_earlier_reset() {
        let status = status_in(TUNER_TIMEOUT);
        idle_reset_after(&status, Duration::from_millis(50));
        set_state(&status, TUNER_DONE_OK);
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(status.lock().unwrap().state, TUNER_DONE_OK);
    }

    /// The packet says whose state it carries, with the reason of that same state: not of the other
    /// one, not one the board said since, and none once it shows something else. Twice.
    #[test]
    fn the_tuner_packet_says_whose_state_it_carries() {
        let one = |slot: u8, failure| TunerLive {
            slot,
            label: format!("t{slot}"),
            connected: true,
            yellow_v: None,
            values: [2.25, 0.5, 400.0, 0.0, 4.5],
            active_edge_v: 2.0,
            idle_edge_v: 2.5,
            edges_clamped: false,
            position: None,
            failure,
            in_use: false,
        };
        let mut status = TunerStatus::default();
        for pass in 0..2 {
            for (slot, other) in [(0u8, 1usize), (2, 0)] {
                let read = |status: &TunerStatus| {
                    let mut live = vec![one(0, Some(TuneFailure::TooLong)), one(2, Some(TuneFailure::TooLong))];
                    mark_in_use(&mut live, slot, status);
                    let back = sdr_remote_core::tuner_settings::decode_tuners(&sdr_remote_core::tuner_settings::encode_tuners(&live));
                    assert_eq!((back[other].in_use, back[other].failure), (false, Some(TuneFailure::TooLong)), "pass {pass}: the other as it was");
                    let mine = back.iter().find(|t| t.in_use).expect("the one in use");
                    assert_eq!(mine.slot, slot);
                    mine.failure
                };
                status.change(TUNER_TIMEOUT, Some(TuneFailure::NoAnswer));
                assert_eq!(read(&status), Some(TuneFailure::NoAnswer), "pass {pass}");
                status.state = TUNER_IDLE;
                assert_eq!(read(&status), None, "pass {pass}: no longer shown as failed");
            }
        }
    }

    /// The slots that tune are the conf's: with slots 0 and 2 (one in between switched off), none
    /// tuning gives none, the one of slot 2 tuning gives 2 and not 1 (its place in the list), both
    /// give both, and one that says it is done falls out. Without a board. Twice. That `Tuners::new`
    /// gives each its place in the conf is pinned in `a_tuner_gets_its_place_in_the_conf`.
    #[test]
    fn the_tuning_slots_are_those_of_the_conf() {
        let tuner = |slot_index: usize| {
            Arc::new(TunerInstance {
                cmd_tx: mpsc::channel().0,
                starts: std::sync::atomic::AtomicU64::new(0),
                status: Arc::new(Mutex::new(TunerStatus::default())),
                bridge: Mcp2221Debug::with_target_serial(Some("none".to_string())),
                model: TunerModel::Jc4s,
                slot_index,
                label: format!("t{slot_index}"),
            })
        };
        let tuners = Tuners { instances: vec![tuner(0), tuner(2)], amplitec_mappings: vec![Some(3), Some(5)] };
        let set = |at: usize, state: u8| tuners.instances[at].status.lock().unwrap().state = state;
        for pass in 0..2 {
            set(0, TUNER_IDLE);
            set(1, TUNER_IDLE);
            assert!(tuners.tuning_slots().is_empty(), "pass {pass}: none");
            set(1, TUNER_TUNING);
            let s = tuners.tuning_slots();
            assert!(s.contains(2) && !s.contains(1) && !s.contains(0), "pass {pass}: the conf's slot, {s:?}");
            set(0, TUNER_TUNING);
            let s = tuners.tuning_slots();
            assert!(s.contains(0) && s.contains(2) && !s.contains(1), "pass {pass}: both, {s:?}");
            set(1, TUNER_DONE_OK);
            assert_eq!(tuners.tuning_slots(), [0usize].into_iter().collect(), "pass {pass}: the other done");
        }
    }

    /// Each slot keeps the frequency its own tune completed on: slots 1 and 2 (none on slot 0) do not
    /// share one, a slot that is no longer done forgets its own only, and one beyond the conf's gives 0.
    /// Twice.
    #[test]
    fn each_slot_keeps_the_frequency_its_tune_completed_on() {
        let mut f = TuneDoneFreqs::default();
        for pass in 0..2u64 {
            let (a, b) = (7_100_000 + pass, 14_200_000 + pass);
            assert_eq!(f.seen(1, true, a), a, "pass {pass}: slot 1 done");
            assert_eq!(f.seen(2, true, b), b, "pass {pass}: slot 2 done, its own");
            assert_eq!(f.seen(1, true, a + 50_000), a, "pass {pass}: slot 1 keeps where it completed");
            assert_eq!(f.seen(2, false, b), 0, "pass {pass}: slot 2 no longer done");
            assert_eq!(f.seen(1, true, a + 50_000), a, "pass {pass}: slot 1 untouched by it");
            assert_eq!(f.seen(crate::config::MAX_TUNERS, true, a), 0, "pass {pass}: beyond the conf");
            assert_eq!(f.seen(1, false, a), 0, "pass {pass}: slot 1 forgets");
        }
        let net = sdr_remote_core::source_text::production_code(include_str!("network.rs"));
        assert_eq!(net.matches("tuner_done_freqs.seen(tuner_ref.slot_index(), tuner_done, current_freq)").count(), 1, "the network asks by the tuner's own slot");
    }

    /// Each tuner's slot is its place in the conf, also with one switched off before it: `Tuners::new`
    /// hands on the conf's index, not its place among the ones that opened. A test cannot open a board,
    /// so this is read from the code.
    #[test]
    fn a_tuner_gets_its_place_in_the_conf() {
        let code = sdr_remote_core::source_text::production_code(include_str!("tuner.rs"));
        assert_eq!(code.matches("for (i, cfg) in configs.iter().enumerate() {").count(), 1, "i is the conf's index");
        assert_eq!(code.matches("TunerInstance::new(i, cfg.clone(),").count(), 1, "and goes to the tuner");
        assert_eq!(code.matches("TunerInstance::new(").count(), 1, "the one place a tuner is made");
        let made = code.find("        Ok(Self {\n            cmd_tx,").expect("where it is made");
        let end = made + code[made..].find("        })").expect("its end");
        assert!(code[made..end].contains("\n            slot_index,\n"), "and keeps the slot it was given");
    }

    /// The list that goes out beside the state of one tuner: that one is in use, with the reason of
    /// the state given and not of its own state, which may be a later one; the other as it is, each
    /// with its own antenna. Without a board. Twice, each in turn.
    #[test]
    fn the_list_goes_with_the_state_of_the_tuner_it_is_sent_for() {
        let failed = |why| {
            let mut status = TunerStatus::default();
            status.change(TUNER_TIMEOUT, Some(why));
            status
        };
        let tuner = |slot_index: usize| {
            Arc::new(TunerInstance {
                cmd_tx: mpsc::channel().0,
                starts: std::sync::atomic::AtomicU64::new(0),
                status: Arc::new(Mutex::new(failed(TuneFailure::TooLong))),
                bridge: Mcp2221Debug::with_target_serial(Some("none".to_string())),
                model: TunerModel::Jc4s,
                slot_index,
                label: format!("t{slot_index}"),
            })
        };
        let tuners = Tuners { instances: vec![tuner(0), tuner(2)], amplitec_mappings: vec![Some(3), None] };
        let sent = failed(TuneFailure::NoAnswer);
        for pass in 0..2 {
            for at in [0usize, 1] {
                let live = tuners.live_with(&tuners.instances[at], &sent);
                assert_eq!(live.iter().map(|t| (t.slot, t.position)).collect::<Vec<_>>(), [(0, Some(3)), (2, None)], "pass {pass}");
                assert_eq!((live[at].in_use, live[at].failure), (true, Some(TuneFailure::NoAnswer)), "pass {pass}: {at}");
                assert_eq!((live[1 - at].in_use, live[1 - at].failure), (false, Some(TuneFailure::TooLong)), "pass {pass}: not {at}");
            }
        }
    }
}

#[cfg(test)]
mod setting_mapping_tests {
    use super::*;
    use sdr_remote_core::tuner_settings::TunerSetting;

    /// Each setting goes to its own knob of the bridge and its own field of
    /// the conf, and comes back from the snapshot as itself: set them all to
    /// different values, then read each back. Two swapped would fail here.
    #[test]
    fn every_setting_goes_to_its_own_knob_and_field_and_back() {
        let bridge = Mcp2221Debug::with_target_serial(Some("no board".into()));
        let values = [2.4, 0.7, 450.0, 1200.0, 3.9];
        for (s, v) in TunerSetting::ALL.into_iter().zip(values) {
            set_on_bridge(&bridge, s, v);
        }
        let live = live_of(&bridge.cached().expect("a setter keeps the values"));
        for (s, v) in TunerSetting::ALL.into_iter().zip(values) {
            assert_eq!(live.value(s), v, "{s:?} back from the bridge");
        }
        let mut t = crate::config::TunerConfig::default();
        for (s, v) in TunerSetting::ALL.into_iter().zip(values) {
            set_in_conf(&mut t, s, v);
        }
        assert_eq!(
            (t.threshold_v, t.hysteresis_v, t.min_press_ms, t.min_tune_ms, t.tuned_below_v),
            (2.4, 0.7, 450, 1200, 3.9)
        );
        assert!(!live.connected, "no board");
    }

    /// A command names its tuner by its slot, exactly; a slot that is not
    /// there is no tuner.
    #[test]
    fn a_command_reaches_the_tuner_of_its_own_slot() {
        assert_eq!(index_of_slot([0, 2], 2), Some(1));
        assert_eq!(index_of_slot([0, 2], 1), None, "a gap is no tuner");
        assert_eq!(index_of_slot([0, 2], 0), Some(0));
        assert_eq!(index_of_slot([0, 2], 3), None);
    }
}

#[cfg(test)]
mod setting_wiring_tests {
    use sdr_remote_core::source_text::production_code;

    /// The server screen and a client's command set a tuner the same way
    /// (`TunerInstance::apply_setting`: the live bridge and the conf), the
    /// bridge clamps to the one source the sliders draw from, and every
    /// tuner's live state goes out in the tuner packet.
    #[test]
    fn the_server_screen_and_a_client_set_a_tuner_the_same_way() {
        let panel = production_code(include_str!("ui/status_panel.rs"));
        // Every setting of the one source has its slider here: a sixth that
        // only the clients draw fails this.
        for s in sdr_remote_core::tuner_settings::TunerSetting::ALL {
            assert_eq!(panel.matches(&format!("inst.apply_setting(TunerSetting::{s:?},")).count(), 1, "{s:?} on the server screen");
        }
        for old in ["bridge.set_threshold_v(", "bridge.set_hysteresis_v(", "bridge.set_min_press_ms(", "bridge.set_min_tune_ms(", "bridge.set_tuned_below_v(", "fn persist_"] {
            assert!(!panel.contains(old), "the screen sets past apply_setting: {old}");
        }
        assert!(panel.matches("range(TunerSetting::").count() >= 2, "the volt sliders take their range from the one source");
        let net = production_code(include_str!("network.rs"));
        // A client's setting goes to the tuner's own thread: the network loop
        // carries the PTT safety net and does not wait on the board.
        assert_eq!(net.matches("t.send_command(crate::tuner::TunerCmd::Set(setting, value));").count(), 1);
        assert!(!net.contains(".apply_setting("), "the network loop sets the bridge itself");
        assert!(!net.contains(".bridge().snapshot()"), "the network loop reads the board");
        let here = production_code(include_str!("tuner.rs"));
        assert!(here.contains(".map(|(t, at)| TunerLive { position: *at, ..t.live() })"), "each tuner with its own antenna");
        assert!(here.contains("let mut live = match self.bridge().cached() {"), "live() reads no USB");
        assert!(here.contains("Ok(TunerCmd::Set(setting, value)) => {\n                apply_setting_to(&bridge, slot_index, setting, value);"));
        assert!(here.contains("Ok(TunerCmd::Set(setting, value)) => apply_setting_to(bridge, slot_index, setting, value),"), "a setting during a tune is not lost");
        assert!(net.contains("CMD_TUNE_SET => match sdr_remote_core::tuner_settings::decode_set(&eq_cmd.data) {"));
        assert!(net.contains("labels: Some(sdr_remote_core::tuner_settings::encode_tuners(&tuners.live_with(in_use, &ts_for_broadcast))),"));
        let dbg = include_str!("mcp2221_debug.rs");
        assert!(dbg.contains("TunerSetting::Threshold.clamp(v)") && dbg.contains("TunerSetting::Hysteresis.clamp(v)"));
        for c in ["MIN_PRESS_MAX_MS", "MIN_TUNE_MAX_MS", "TUNED_BELOW_MAX_V"] {
            assert!(dbg.contains(&format!("= sdr_remote_core::tuner_settings::{c};")), "{c} from the one source");
        }
    }
}
