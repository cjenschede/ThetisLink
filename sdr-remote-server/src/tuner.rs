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
use sdr_remote_core::tuner_settings::{TunerLive, TunerSetting};

#[derive(Clone, Debug)]
pub struct TunerStatus {
    /// 0=Idle, 1=Tuning, 2=DoneOk, 3=Timeout, 4=Aborted
    pub state: u8,
    pub connected: bool,
    /// True if DONE_OK but VFO moved >25 kHz from tuned freq
    /// (network tick sets/clears it).
    pub stale: bool,
}

impl Default for TunerStatus {
    fn default() -> Self {
        Self { state: TUNER_IDLE, connected: false, stale: false }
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
    StartTune,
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

    pub fn status(&self) -> TunerStatus {
        self.status.lock().unwrap().clone()
    }

    /// Reset DONE_OK state back to IDLE (e.g. after band change).
    pub fn reset_done(&self) {
        let mut s = self.status.lock().unwrap();
        if s.state == TUNER_DONE_OK {
            s.state = TUNER_IDLE;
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
            },
        };
        live.slot = self.slot_index() as u8;
        live.label = self.label().to_string();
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
    status.lock().unwrap().state = state;
}

/// Whether an abort came in during a tune. A setting that comes in meanwhile
/// is applied at once, as the server screen does during a tune; it is not lost.
fn check_abort(cmd_rx: &mpsc::Receiver<TunerCmd>, bridge: &Mcp2221Debug, slot_index: usize) -> bool {
    loop {
        match cmd_rx.try_recv() {
            Ok(TunerCmd::AbortTune) => return true,
            Ok(TunerCmd::Set(setting, value)) => apply_setting_to(bridge, slot_index, setting, value),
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

/// Back to Idle after `delay`, but only when the state is still the one it was
/// when this was scheduled: a refused press followed by a tune that is done
/// within the 3 s keeps its "Tune OK".
fn idle_reset_after(status: &Arc<Mutex<TunerStatus>>, delay: Duration) {
    let scheduled = status.lock().unwrap().state;
    let status = status.clone();
    std::thread::spawn(move || {
        std::thread::sleep(delay);
        let mut s = status.lock().unwrap();
        if s.state == scheduled && s.state != TUNER_TUNING && s.state != TUNER_IDLE {
            s.state = TUNER_IDLE;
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
            Ok(TunerCmd::StartTune) => {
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
                    set_state(&status, TUNER_TIMEOUT);
                    schedule_idle_reset(&status);
                    continue;
                }
                status.lock().unwrap().connected = true;
                run_tune_sequence(&bridge, slot_index, &cmd_rx, &status, &cat_tx, &spe, &rf2k, &label);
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
                                s.state = TUNER_IDLE;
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
) {
    info!("{}: starting tune sequence", label);
    set_state(status, TUNER_TUNING);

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
            set_state(status, TUNER_TIMEOUT);
            schedule_idle_reset(status);
            return;
        }
    }

    // Step 1 - PA(s) to Standby.
    let restore_spe = safe_tune_standby(spe, label);
    let restore_rf2k = safe_tune_standby_rf2k(rf2k, label);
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
        if check_abort(cmd_rx, bridge, slot_index) {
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
            set_state(status, TUNER_TIMEOUT);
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
    // press has lasted min_press since GP2 HIGH. The ACK lands 0.1 to 0.2 s in,
    // depending on where the 100 ms ADC poll falls, so a hold counted from the
    // ACK would give a press of varying length. The hold sleeps in poll-sized
    // steps so an abort still lands within one step.
    while start.elapsed() < min_press {
        if check_abort(cmd_rx, bridge, slot_index) {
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

    // Step 4 - Carrier ON so the tuner has RF to chew on.
    if cat_tx.blocking_send("ZZTU1;".to_string()).is_err() {
        warn!("{}: failed to send ZZTU1 after ACK, aborting", label);
        set_state(status, TUNER_ABORTED);
        schedule_idle_reset(status);
        if restore_spe { safe_tune_operate(spe, label); }
        if restore_rf2k { safe_tune_operate_rf2k(rf2k, label); }
        return;
    }
    info!("{}: tune carrier ON (ZZTU1); waiting for ADC to return to idle", label);

    // Step 5 - wait for tune complete (ADC back above the idle threshold).
    // Same dedup as the ACK wait in step 2: only count a consecutive idle edge when
    // last_adc_at advances, so rate-limited cached samples don't double-count.
    let mut consecutive_idle = 0usize;
    let mut last_seen_at: Option<Instant> = None;
    let mut early_idle_logged = false;
    loop {
        if check_abort(cmd_rx, bridge, slot_index) {
            info!("{}: tune aborted at {:.2}s (waiting for idle)", label, start.elapsed().as_secs_f32());
            let _ = cat_tx.blocking_send("ZZTU0;".to_string());
            set_state(status, TUNER_ABORTED);
            schedule_idle_reset(status);
            if restore_spe { safe_tune_operate(spe, label); }
            if restore_rf2k { safe_tune_operate_rf2k(rf2k, label); }
            return;
        }
        if start.elapsed() > Duration::from_secs(TUNE_COMPLETE_TIMEOUT_SECS) {
            warn!("{}: tune complete timeout at {} s", label, TUNE_COMPLETE_TIMEOUT_SECS);
            let _ = cat_tx.blocking_send("ZZTU0;".to_string());
            set_state(status, TUNER_TIMEOUT);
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
                        let _ = cat_tx.blocking_send("ZZTU0;".to_string());
                        let settled = settled_yellow_v(bridge, raw);
                        if timing.tuned_below_v > 0.0 && settled >= timing.tuned_below_v {
                            warn!(
                                "{}: NOT tuned - yellow settled at {:.2} V, at or above tuned_below {:.2} V",
                                label, settled, timing.tuned_below_v
                            );
                            set_state(status, TUNER_TIMEOUT);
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
        Arc::new(Mutex::new(TunerStatus { state, connected: true, stale: false }))
    }

    /// A Timeout goes back to Idle after the delay.
    #[test]
    fn a_timeout_goes_back_to_idle() {
        let status = status_in(TUNER_TIMEOUT);
        idle_reset_after(&status, Duration::from_millis(20));
        std::thread::sleep(Duration::from_millis(150));
        assert_eq!(status.lock().unwrap().state, TUNER_IDLE);
    }

    /// A refused press (Timeout) followed by a tune that is done within the
    /// delay: the reset of the refusal leaves the new "Tune OK" alone.
    #[test]
    fn a_later_tune_ok_is_not_wiped_by_an_earlier_reset() {
        let status = status_in(TUNER_TIMEOUT);
        idle_reset_after(&status, Duration::from_millis(50));
        status.lock().unwrap().state = TUNER_DONE_OK;
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(status.lock().unwrap().state, TUNER_DONE_OK);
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
        assert!(here.contains("let mut live = match self.bridge().cached() {"), "live() reads no USB");
        assert!(here.contains("Ok(TunerCmd::Set(setting, value)) => {\n                apply_setting_to(&bridge, slot_index, setting, value);"));
        assert!(here.contains("Ok(TunerCmd::Set(setting, value)) => apply_setting_to(bridge, slot_index, setting, value),"), "a setting during a tune is not lost");
        assert!(net.contains("CMD_TUNE_SET => match sdr_remote_core::tuner_settings::decode_set(&eq_cmd.data) {"));
        assert!(net.contains("labels: Some(sdr_remote_core::tuner_settings::encode_tuners("));
        let dbg = include_str!("mcp2221_debug.rs");
        assert!(dbg.contains("TunerSetting::Threshold.clamp(v)") && dbg.contains("TunerSetting::Hysteresis.clamp(v)"));
        for c in ["MIN_PRESS_MAX_MS", "MIN_TUNE_MAX_MS", "TUNED_BELOW_MAX_V"] {
            assert!(dbg.contains(&format!("= sdr_remote_core::tuner_settings::{c};")), "{c} from the one source");
        }
    }
}
