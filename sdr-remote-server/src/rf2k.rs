// SPDX-License-Identifier: GPL-2.0-or-later

use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use log::{debug, info, warn};

use crate::antenna_air::AntennaAir;
use serde::{Deserialize, Serialize};

/// RF2K-S power amplifier HTTP controller.
/// Communicates via REST API on the Raspberry Pi (port 8080).
/// Polls status every ~200ms, sends commands via HTTP.
pub struct Rf2k {
    cmd_tx: mpsc::Sender<Rf2kCmd>,
    status: Arc<Mutex<Rf2kStatus>>,
    /// Whether something transmits: no other antenna then.
    air: Arc<AntennaAir>,
}

/// Observed operate-mode for the drive observer.
/// Thin wrapper so the observer event type reads naturally in match patterns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Rf2kMode {
    Standby,
    Operate,
}

#[derive(Clone, Debug)]
pub struct Rf2kStatus {
    pub connected: bool,
    // Operate/PTT
    pub operate: bool,
    pub ptt: bool,
    // Band/Freq
    pub band: u8,               // index 0-10 (BAND_VALUES mapping)
    pub frequency_khz: u16,
    // Power
    pub temperature_x10: u16,   // degC x 10
    pub voltage_x10: u16,       // V x 10
    pub current_x10: u16,       // A x 10
    pub forward_w: u16,
    pub reflected_w: u16,
    pub swr_x100: u16,          // x 100 (125 = 1.25)
    pub max_forward_w: u16,
    pub max_reflected_w: u16,
    pub max_swr_x100: u16,
    // Error
    pub error_state: u8,        // 0=None
    pub error_text: String,
    // Antenna
    pub antenna_type: u8,       // 0=Internal, 1=External
    pub antenna_number: u8,     // 1-4
    // Tuner
    pub tuner_mode: u8,         // 0=OFF,1=BYPASS,2=MANUAL,3=AUTO_TUNING,4=AUTO,5=AUTO_FROM_AUTO
    pub tuner_setup: String,    // "CL"/"LC"/"BYPASS"/"NOT TUNED"
    pub tuner_l_nh: u16,
    pub tuner_c_pf: u16,
    pub tuner_freq_khz: u16,
    pub segment_size_khz: u16,
    // Drive
    pub drive_w: u16,
    pub modulation: String,     // "SSB"/"AM"/"CONT"
    pub max_power_w: u16,
    // Device
    pub device_name: String,
    // Debug
    pub debug_available: bool,
    pub bias_pct_x10: u16,
    pub psu_source: u8,
    pub uptime_s: u32,
    pub tx_time_s: u32,
    pub error_count: u16,
    pub error_history: Vec<(String, String)>, // (time, error)
    pub storage_bank: u16,
    pub hw_revision: String,
    pub frq_delay: u16,
    pub autotune_threshold_x10: u16,
    pub dac_alc: u16,
    pub high_power: bool,
    pub tuner_6m: bool,
    pub band_gap_allowed: bool,
    pub controller_version: u16,
    // Drive config: SSB, AM, CONT (`sdr_remote_core::rf2k_drive`).
    pub drive_config: sdr_remote_core::rf2k_drive::DriveTable,
}

impl Default for Rf2kStatus {
    fn default() -> Self {
        Self {
            connected: false,
            operate: false,
            ptt: false,
            band: 0,
            frequency_khz: 0,
            temperature_x10: 0,
            voltage_x10: 0,
            current_x10: 0,
            forward_w: 0,
            reflected_w: 0,
            swr_x100: 100,
            max_forward_w: 0,
            max_reflected_w: 0,
            max_swr_x100: 100,
            error_state: 0,
            error_text: String::new(),
            antenna_type: 0,
            antenna_number: 1,
            tuner_mode: 0,
            tuner_setup: String::new(),
            tuner_l_nh: 0,
            tuner_c_pf: 0,
            tuner_freq_khz: 0,
            segment_size_khz: 0,
            drive_w: 0,
            modulation: String::new(),
            max_power_w: 0,
            device_name: String::new(),
            debug_available: false,
            bias_pct_x10: 0,
            psu_source: 0,
            uptime_s: 0,
            tx_time_s: 0,
            error_count: 0,
            error_history: Vec::new(),
            storage_bank: 0,
            hw_revision: String::new(),
            frq_delay: 0,
            autotune_threshold_x10: 0,
            dac_alc: 0,
            high_power: false,
            tuner_6m: false,
            band_gap_allowed: false,
            controller_version: 0,
            drive_config: [[0; 11]; 3],
        }
    }
}

pub enum Rf2kCmd {
    SetOperate(bool),           // true=Operate, false=Standby
    Tune,
    SetAntenna { antenna_type: u8, number: u8 }, // type 0=Internal, 1=External
    ErrorReset,
    Close,                      // FW Close (shutdown Pi)
    // Tuner controls
    TunerMode(u8),              // 0=MANUAL, 1=AUTO
    TunerBypass(bool),          // true=bypass on, false=bypass off
    TunerReset,
    TunerStore,
    TunerLUp,
    TunerLDown,
    TunerCUp,
    TunerCDown,
    TunerK,                     // Cycle K coefficient (CL->LC->BYPASS)
    // Drive controls
    DriveUp,
    DriveDown,
    // Debug controls
    SetHighPower(bool),
    SetTuner6m(bool),
    SetBandGap(bool),
    FrqDelayUp,
    FrqDelayDown,
    AutotuneThresholdUp,
    AutotuneThresholdDown,
    DacAlcUp,
    DacAlcDown,
    ZeroFRAM,
    SetDriveConfig(sdr_remote_core::rf2k_drive::DriveChange),
}

// JSON response structs for Pi REST API
#[derive(Deserialize)]
struct ValueUnit {
    value: serde_json::Value,
    #[allow(dead_code)]
    unit: Option<String>,
}

#[derive(Deserialize)]
struct ValueMaxUnit {
    value: serde_json::Value,
    max_value: Option<serde_json::Value>,
    #[allow(dead_code)]
    unit: Option<String>,
}

#[derive(Deserialize)]
struct PowerResponse {
    temperature: ValueUnit,
    voltage: ValueUnit,
    current: ValueUnit,
    forward: ValueMaxUnit,
    reflected: ValueMaxUnit,
    swr: ValueMaxUnit,
}

#[derive(Deserialize)]
struct DataResponse {
    band: ValueUnit,
    frequency: ValueUnit,
    status: String,
}

#[derive(Deserialize)]
struct TunerResponse {
    mode: String,
    setup: Option<String>,
    #[serde(rename = "L")]
    l: Option<ValueUnit>,
    #[serde(rename = "C")]
    c: Option<ValueUnit>,
    tuned_frequency: Option<ValueUnit>,
    segment_size: Option<ValueUnit>,
}

#[derive(Deserialize)]
struct AntennaResponse {
    #[serde(rename = "type")]
    antenna_type: String,
    number: u8,
}

#[derive(Deserialize)]
struct OperateResponse {
    operate_mode: String,
}

#[derive(Deserialize)]
struct DriveResponse {
    has_drive: bool,
    drive_power: u16,
    modulation: Option<String>,
    max_power: Option<u16>,
}

#[derive(Deserialize)]
struct InfoResponse {
    device: Option<String>,
    #[allow(dead_code)]
    software_version: Option<serde_json::Value>,
    #[allow(dead_code)]
    custom_device_name: Option<String>,
}

#[derive(Deserialize)]
struct DebugResponse {
    bias_pct: Option<f64>,
    psu_source: Option<serde_json::Value>,
    uptime_s: Option<u32>,
    tx_time_s: Option<u32>,
    error_count: Option<u16>,
    error_history: Option<Vec<ErrorHistoryEntry>>,
    storage_bank: Option<serde_json::Value>,
    hw_revision: Option<String>,
    frq_delay: Option<serde_json::Value>,
    autotune_threshold: Option<f64>,
    dac_alc: Option<serde_json::Value>,
    high_power: Option<bool>,
    tuner_6m: Option<bool>,
    band_gap_allowed: Option<bool>,
    controller_version: Option<u16>,
}

#[derive(Deserialize)]
struct ErrorHistoryEntry {
    time: String,
    error: String,
}

/// The Pi's drive table, read and written back with the same field names
/// (build 206: the write was a hand-written `json!` that a swap
/// of `ssb` and `am` left green, and every save would have swapped both rows on
/// the Pi).
#[derive(Deserialize, Serialize)]
struct DriveConfigResponse {
    ssb: Vec<u8>,
    am: Vec<u8>,
    cont: Vec<u8>,
}

impl DriveConfigResponse {
    /// The Pi's arrays by row of `sdr_remote_core::rf2k_drive` - the one
    /// place where its names meet the row order, for the read and the write.
    fn row_mut(&mut self, category: u8) -> &mut Vec<u8> {
        match category {
            0 => &mut self.ssb,
            1 => &mut self.am,
            _ => &mut self.cont,
        }
    }

    /// One changed cell into the Pi's table, before the save writes it back
    /// (this was two lines in `execute_command`, where a swap
    /// of row and band stayed green). A band outside the Pi's row is left
    /// alone, and so is a row outside the shared order - `row_mut` would put
    /// that one in CONT. The save then writes the table as it
    /// was, and the screen follows it back.
    fn apply(&mut self, change: sdr_remote_core::rf2k_drive::DriveChange) {
        if change.category as usize >= sdr_remote_core::rf2k_drive::ROWS {
            return;
        }
        if let Some(cell) = self.row_mut(change.category).get_mut(change.band as usize) {
            *cell = change.value;
        }
    }
}

impl Rf2k {
    /// Create an RF2K-S controller.
    ///
    /// `thetis_drive_level` is an optional shared atomic holding the current
    /// Thetis drive percentage as parsed from CAT/TCI. When provided, the
    /// drive-restore observer runs alongside the poll loop and logs
    /// RF2K-S operate-mode transitions against Thetis' ZZPC readings. When
    /// `None`, the observer is disabled and the controller behaves as before.
    pub fn new(
        addr: &str,
        cat_tx: Option<tokio::sync::mpsc::Sender<String>>,
        thetis_drive_level: Option<Arc<AtomicU8>>,
    ) -> Self {
        let (cmd_tx, cmd_rx) = mpsc::channel::<Rf2kCmd>();
        let status = Arc::new(Mutex::new(Rf2kStatus::default()));

        let status_for_thread = status.clone();
        let air = Arc::new(AntennaAir::default());
        let air_for_thread = air.clone();
        let base_url = format!("http://{}", addr);

        std::thread::Builder::new()
            .name("rf2k-http".to_string())
            .spawn(move || {
                rf2k_thread(cmd_rx, status_for_thread, air_for_thread, &base_url, cat_tx, thetis_drive_level);
            })
            .expect("Failed to spawn RF2K thread");

        Self { cmd_tx, status, air }
    }

    /// Whether something transmits, as the network loop and the client commands read it.
    pub fn air(&self) -> &AntennaAir {
        &self.air
    }

    /// Whether it may go to another antenna now, for the buttons of the server screen.
    pub fn antenna_may_switch(&self) -> bool {
        antenna_may_switch(self.air.noted(), &self.status.lock().unwrap())
    }

    /// A request for an antenna (type 0 internal 1 to 4, 1 external), the one way to it: refused
    /// while something transmits. The HTTP thread looks once more before it sends
    /// (`antenna_now`), since a command can wait there behind a slow answer.
    pub fn request_antenna(&self, antenna_type: u8, number: u8, from: &str) -> bool {
        let name = antenna_name(antenna_type, number);
        if !self.antenna_may_switch() {
            warn!("RF2K-S: antenna {name} ({from}) refused: something is on the air, or the amplifier does not answer");
            return false;
        }
        info!("RF2K-S: antenna {name} asked ({from})");
        self.send_command(Rf2kCmd::SetAntenna { antenna_type, number });
        true
    }

    pub fn send_command(&self, cmd: Rf2kCmd) {
        let _ = self.cmd_tx.send(cmd);
    }

    pub fn status(&self) -> Rf2kStatus {
        self.status.lock().unwrap().clone()
    }
}

/// Whether the amplifier may go to another antenna: not while something transmits, by our own
/// account or by the power it measures (30 W, as for its tuner: below that the reading of an idle
/// amplifier may lie), nor while it does not answer: its own account is old then. Its interface
/// does not say whether its PTT input is on.
fn antenna_may_switch(on_the_air: bool, amplifier: &Rf2kStatus) -> bool {
    !on_the_air && amplifier.connected && amplifier.forward_w < 30
}

/// The last look at an antenna command, right before it is sent: `air_free` reads the air at
/// this moment (`AntennaAir::free_now`). Sends it or says why not.
fn antenna_now(
    (antenna_type, number): (u8, u8),
    tune_carrier: bool,
    air_free: impl FnOnce() -> bool,
    amplifier: &Rf2kStatus,
    send: impl FnOnce() -> Result<(), String>,
) -> bool {
    let name = antenna_name(antenna_type, number);
    if tune_carrier || !antenna_may_switch(!air_free(), amplifier) {
        warn!("RF2K-S: antenna {name} refused right before it was sent: something transmits, or that is not known");
        return false;
    }
    match send() {
        Ok(()) => {
            info!("RF2K-S: antenna {name} sent");
            true
        }
        Err(e) => {
            warn!("RF2K-S: antenna {name} not taken by the amplifier: {e}");
            false
        }
    }
}

fn antenna_name(antenna_type: u8, number: u8) -> String {
    if antenna_type == 1 { "Ext".to_string() } else { number.to_string() }
}

fn rf2k_thread(
    cmd_rx: mpsc::Receiver<Rf2kCmd>,
    status: Arc<Mutex<Rf2kStatus>>,
    air: Arc<AntennaAir>,
    base_url: &str,
    cat_tx: Option<tokio::sync::mpsc::Sender<String>>,
    thetis_drive_level: Option<Arc<AtomicU8>>,
) {
    info!("RF2K-S HTTP thread started, polling {}", base_url);

    let client = reqwest::blocking::Client::builder()
        .connect_timeout(Duration::from_secs(2))
        .timeout(Duration::from_secs(3))
        .connection_verbose(false)
        .pool_max_idle_per_host(0) // no keep-alive: fresh TCP per request
        .build()
        .expect("Failed to create HTTP client");

    let mut consecutive_failures: u32 = 0;
    let mut tune_carrier_active = false;
    let mut poll_cycle: u32 = 0;
    let mut drive_config_fetched = false;
    let mut drive_observer = DriveObserverState::new();

    // Fetch device info once at startup
    match fetch_info(&client, base_url) {
        Ok(name) => {
            let mut s = status.lock().unwrap();
            s.device_name = name;
            info!("RF2K-S device: {}", s.device_name);
        }
        Err(e) => {
            warn!("RF2K-S initial info fetch failed: {}", e);
        }
    }

    loop {
        match cmd_rx.recv_timeout(Duration::from_millis(200)) {
            Ok(Rf2kCmd::Tune) => {
                // Automated tune sequence: ZZTU1 -> wait -> tune -> wait -> poll -> ZZTU0
                if let Some(ref tx) = cat_tx {
                    let _ = tx.blocking_send("ZZTU1;".to_string());
                    info!("RF2K-S tune: carrier ON (ZZTU1)");
                }
                // Wait for Thetis to start carrier + RF2K-S to detect input power
                std::thread::sleep(Duration::from_millis(1500));
                execute_command(&client, base_url, &Rf2kCmd::Tune);
                // Wait for Pi to enter AUTO_TUNING state before polling
                std::thread::sleep(Duration::from_millis(2000));
                tune_carrier_active = true;
            }
            Ok(Rf2kCmd::SetAntenna { antenna_type, number }) => {
                let mut amplifier = status.lock().unwrap().clone();
                // After a poll that failed what it said of its PTT and power is old.
                amplifier.connected &= consecutive_failures == 0;
                if antenna_now((antenna_type, number), tune_carrier_active, || air.free_now(), &amplifier, || put_antenna(&client, base_url, antenna_type, number)) {
                    // Brief delay then poll
                    std::thread::sleep(Duration::from_millis(100));
                }
            }
            Ok(cmd) => {
                let is_drive_config = matches!(cmd, Rf2kCmd::SetDriveConfig(_));
                execute_command(&client, base_url, &cmd);
                // Refetch drive config after SetDriveConfig
                if is_drive_config {
                    if let Ok(mut dc) = fetch_drive_config(&client, base_url) {
                        apply_drive_config(&mut status.lock().unwrap(), &mut dc);
                    }
                }
                // Brief delay then poll
                std::thread::sleep(Duration::from_millis(100));
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                // Normal poll cycle
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                info!("RF2K-S command channel closed, stopping");
                break;
            }
        }

        // Poll status
        match poll_status(&client, base_url) {
            Ok(new_status) => {
                // Check if tune sequence completed
                if tune_carrier_active {
                    // tuner_mode 3=AUTO_TUNING, 5=AUTO_TUNING_FROM_AUTO
                    if new_status.tuner_mode != 3 && new_status.tuner_mode != 5 {
                        tune_carrier_active = false;
                        if let Some(ref tx) = cat_tx {
                            let _ = tx.blocking_send("ZZTU0;".to_string());
                            info!("RF2K-S tune: complete, carrier OFF (ZZTU0)");
                        }
                    }
                }

                {
                    let mut s = status.lock().unwrap();
                    // Preserve debug fields that are updated separately
                    let device_name = s.device_name.clone();
                    let debug_available = s.debug_available;
                    let bias_pct_x10 = s.bias_pct_x10;
                    let psu_source = s.psu_source;
                    let uptime_s = s.uptime_s;
                    let tx_time_s = s.tx_time_s;
                    let error_count = s.error_count;
                    let error_history = std::mem::take(&mut s.error_history);
                    let storage_bank = s.storage_bank;
                    let hw_revision = std::mem::take(&mut s.hw_revision);
                    let frq_delay = s.frq_delay;
                    let autotune_threshold_x10 = s.autotune_threshold_x10;
                    let dac_alc = s.dac_alc;
                    let high_power = s.high_power;
                    let tuner_6m = s.tuner_6m;
                    let band_gap_allowed = s.band_gap_allowed;
                    let controller_version = s.controller_version;
                    let drive_config = s.drive_config;

                    *s = new_status;
                    s.device_name = device_name;
                    s.connected = true;
                    // Restore debug/drive fields
                    s.debug_available = debug_available;
                    s.bias_pct_x10 = bias_pct_x10;
                    s.psu_source = psu_source;
                    s.uptime_s = uptime_s;
                    s.tx_time_s = tx_time_s;
                    s.error_count = error_count;
                    s.error_history = error_history;
                    s.storage_bank = storage_bank;
                    s.hw_revision = hw_revision;
                    s.frq_delay = frq_delay;
                    s.autotune_threshold_x10 = autotune_threshold_x10;
                    s.dac_alc = dac_alc;
                    s.high_power = high_power;
                    s.tuner_6m = tuner_6m;
                    s.band_gap_allowed = band_gap_allowed;
                    s.controller_version = controller_version;
                    s.drive_config = drive_config;
                } // lock dropped here

                // Drive observer: feed latest polled operate-mode and Thetis
                // ZZPC (if shared). Logs transitions and, when Thetis fails
                // to restore the pre-Operate drive on its own (typically
                // after a host-restart that orphaned the in-memory snapshot),
                // pushes the persisted saved drive back via ZZPC{val:03};.
                if let Some(ref drive_arc) = thetis_drive_level {
                    let operate_now = status.lock().unwrap().operate;
                    let zzpc_now = drive_arc.load(Ordering::Relaxed);
                    drive_observer.tick(operate_now, zzpc_now);
                    if let Some(v) = drive_observer.take_pending_restore() {
                        if let Some(ref tx) = cat_tx {
                            let _ = tx.blocking_send(format!("ZZPC{:03};", v));
                        }
                    }
                }

                if consecutive_failures > 0 {
                    info!("RF2K-S reconnected after {} failures", consecutive_failures);
                }
                consecutive_failures = 0;
                poll_cycle += 1;

                // Secondary poll: debug info every ~5s (25 cycles × 200ms)
                // NOTE: lock must NOT be held here - fetch_debug does HTTP I/O
                if poll_cycle % 25 == 1 {
                    if let Ok(dbg) = fetch_debug(&client, base_url) {
                        let mut s = status.lock().unwrap();
                        apply_debug(&mut s, dbg);
                        s.debug_available = true;
                    }
                }

                // Drive config: fetch at startup, after SetDriveConfig, and
                // again once the Pi is back after an outage (below).
                if !drive_config_fetched {
                    if let Ok(mut dc) = fetch_drive_config(&client, base_url) {
                        apply_drive_config(&mut status.lock().unwrap(), &mut dc);
                        drive_config_fetched = true;
                        info!("RF2K-S drive config loaded");
                    }
                }
            }
            Err(e) => {
                consecutive_failures += 1;
                if consecutive_failures <= 5 || consecutive_failures % 20 == 0 {
                    warn!("RF2K-S poll failed ({}x): {} [url={}]", consecutive_failures, e, base_url);
                }
                if consecutive_failures >= 3 {
                    status.lock().unwrap().connected = false;
                    // The Pi may come back restarted, or changed through its
                    // own web page: read its drive table again then, not keep
                    // the one from before.
                    drive_config_fetched = false;
                }
                // Safety: if we lost connection during tune, turn off carrier
                if tune_carrier_active && consecutive_failures >= 3 {
                    tune_carrier_active = false;
                    if let Some(ref tx) = cat_tx {
                        let _ = tx.blocking_send("ZZTU0;".to_string());
                        warn!("RF2K-S tune: lost connection, carrier OFF (ZZTU0)");
                    }
                }
            }
        }
    }

    // Safety: turn off carrier if thread exits during tune
    if tune_carrier_active {
        if let Some(ref tx) = cat_tx {
            let _ = tx.blocking_send("ZZTU0;".to_string());
        }
    }

    status.lock().unwrap().connected = false;
    info!("RF2K-S HTTP thread stopped");
}

fn fetch_info(client: &reqwest::blocking::Client, base_url: &str) -> Result<String, String> {
    let resp: InfoResponse = get_json(client, &format!("{}/info", base_url))?;
    Ok(resp.device.unwrap_or_else(|| "RF2K-S".to_string()))
}

fn get_json<T: serde::de::DeserializeOwned>(client: &reqwest::blocking::Client, url: &str) -> Result<T, String> {
    let resp = client
        .get(url)
        .send()
        .map_err(|e| format!("request {}: {}", url, e))?;
    let status = resp.status();
    if !status.is_success() {
        let body = resp.text().unwrap_or_default();
        return Err(format!("{} returned {} - {}", url, status, body));
    }
    let body = resp.text().map_err(|e| format!("{} read: {}", url, e))?;
    serde_json::from_str(&body).map_err(|e| format!("{} parse: {}; body: {}", url, e, &body[..body.len().min(200)]))
}

fn poll_status(client: &reqwest::blocking::Client, base_url: &str) -> Result<Rf2kStatus, String> {
    let mut s = Rf2kStatus::default();

    // GET /power
    let power: PowerResponse = get_json(client, &format!("{}/power", base_url))?;

    s.temperature_x10 = parse_f64_x10(&power.temperature.value);
    s.voltage_x10 = parse_f64_x10(&power.voltage.value);
    s.current_x10 = parse_f64_x10(&power.current.value);
    s.forward_w = parse_u16(&power.forward.value);
    s.reflected_w = parse_u16(&power.reflected.value);
    s.swr_x100 = parse_f64_x100(&power.swr.value);
    s.max_forward_w = power.forward.max_value.as_ref().map(parse_u16).unwrap_or(0);
    s.max_reflected_w = power.reflected.max_value.as_ref().map(parse_u16).unwrap_or(0);
    s.max_swr_x100 = power.swr.max_value.as_ref().map(parse_f64_x100).unwrap_or(100);

    // GET /data
    let data: DataResponse = get_json(client, &format!("{}/data", base_url))?;

    s.band = parse_band(&data.band.value);
    s.frequency_khz = parse_u16(&data.frequency.value);
    parse_error_state(&data.status, &mut s);

    // GET /tuner
    let tuner: TunerResponse = get_json(client, &format!("{}/tuner", base_url))?;

    s.tuner_mode = parse_tuner_mode(&tuner.mode);
    s.tuner_setup = tuner.setup.unwrap_or_default();
    s.tuner_l_nh = tuner.l.as_ref().map(|v| parse_u16(&v.value)).unwrap_or(0);
    s.tuner_c_pf = tuner.c.as_ref().map(|v| parse_u16(&v.value)).unwrap_or(0);
    s.tuner_freq_khz = tuner.tuned_frequency.as_ref().map(|v| parse_u16(&v.value)).unwrap_or(0);
    s.segment_size_khz = tuner.segment_size.as_ref().map(|v| parse_u16(&v.value)).unwrap_or(0);

    // GET /antennas/active
    let antenna: AntennaResponse = get_json(client, &format!("{}/antennas/active", base_url))?;

    s.antenna_type = if antenna.antenna_type == "EXTERNAL" { 1 } else { 0 };
    s.antenna_number = antenna.number;

    // GET /operate-mode
    let operate: OperateResponse = get_json(client, &format!("{}/operate-mode", base_url))?;

    s.operate = operate.operate_mode == "OPERATE";

    // GET /drive (optional - don't fail poll if drive endpoint unavailable)
    if let Ok(drive) = get_json::<DriveResponse>(client, &format!("{}/drive", base_url)) {
        if drive.has_drive {
            s.drive_w = drive.drive_power;
            s.modulation = drive.modulation.unwrap_or_default();
            s.max_power_w = drive.max_power.unwrap_or(100);
        }
    }

    debug!(
        "RF2K-S: op={} band={} fwd={}W ref={}W swr={:.2} drv={}W err={}",
        if s.operate { "OPR" } else { "STBY" },
        s.band, s.forward_w, s.reflected_w,
        s.swr_x100 as f32 / 100.0, s.drive_w, s.error_state,
    );

    Ok(s)
}

/// Asks the amplifier for an antenna; a refusal of its own is an error too.
fn put_antenna(client: &reqwest::blocking::Client, base_url: &str, antenna_type: u8, number: u8) -> Result<(), String> {
    let body = if antenna_type == 1 {
        serde_json::json!({"type": "EXTERNAL"})
    } else {
        serde_json::json!({"type": "INTERNAL", "number": number})
    };
    client
        .put(format!("{}/antennas/active", base_url))
        .json(&body)
        .send()
        .and_then(|r| r.error_for_status())
        .map(|_| ())
        .map_err(|e| e.to_string())
}

fn execute_command(client: &reqwest::blocking::Client, base_url: &str, cmd: &Rf2kCmd) {
    let result = match cmd {
        Rf2kCmd::SetOperate(operate) => {
            let mode = if *operate { "OPERATE" } else { "STANDBY" };
            client
                .put(format!("{}/operate-mode", base_url))
                .json(&serde_json::json!({"operate_mode": mode}))
                .send()
                .map(|_| ())
                .map_err(|e| e.to_string())
        }
        Rf2kCmd::Tune => {
            client
                .post(format!("{}/tune", base_url))
                .send()
                .map(|_| ())
                .map_err(|e| e.to_string())
        }
        // Only through `antenna_now`, which looks at the air first.
        Rf2kCmd::SetAntenna { .. } => Err("an antenna is not sent from here".to_string()),
        Rf2kCmd::ErrorReset => {
            client
                .post(format!("{}/error/reset", base_url))
                .send()
                .and_then(|r| {
                    let st = r.status();
                    if !st.is_success() {
                        warn!("RF2K-S /error/reset returned HTTP {}", st);
                    }
                    Ok(())
                })
                .map_err(|e| e.to_string())
        }
        Rf2kCmd::Close => {
            client
                .post(format!("{}/system/close", base_url))
                .send()
                .map(|_| ())
                .map_err(|e| e.to_string())
        }
        Rf2kCmd::TunerMode(mode) => {
            let mode_str = if *mode == 1 { "AUTO" } else { "MANUAL" };
            client
                .put(format!("{}/tuner/mode", base_url))
                .json(&serde_json::json!({"mode": mode_str}))
                .send()
                .map(|_| ())
                .map_err(|e| e.to_string())
        }
        Rf2kCmd::TunerBypass(on) => {
            client
                .put(format!("{}/tuner/bypass", base_url))
                .json(&serde_json::json!({"bypass": *on}))
                .send()
                .map(|_| ())
                .map_err(|e| e.to_string())
        }
        Rf2kCmd::TunerReset => {
            client
                .post(format!("{}/tuner/reset", base_url))
                .send()
                .map(|_| ())
                .map_err(|e| e.to_string())
        }
        Rf2kCmd::TunerStore => {
            client
                .post(format!("{}/tuner/store", base_url))
                .send()
                .map(|_| ())
                .map_err(|e| e.to_string())
        }
        Rf2kCmd::TunerLUp => {
            client
                .put(format!("{}/tuner/l", base_url))
                .json(&serde_json::json!({"delta": 1}))
                .send()
                .map(|_| ())
                .map_err(|e| e.to_string())
        }
        Rf2kCmd::TunerLDown => {
            client
                .put(format!("{}/tuner/l", base_url))
                .json(&serde_json::json!({"delta": -1}))
                .send()
                .map(|_| ())
                .map_err(|e| e.to_string())
        }
        Rf2kCmd::TunerCUp => {
            client
                .put(format!("{}/tuner/c", base_url))
                .json(&serde_json::json!({"delta": 1}))
                .send()
                .map(|_| ())
                .map_err(|e| e.to_string())
        }
        Rf2kCmd::TunerCDown => {
            client
                .put(format!("{}/tuner/c", base_url))
                .json(&serde_json::json!({"delta": -1}))
                .send()
                .map(|_| ())
                .map_err(|e| e.to_string())
        }
        Rf2kCmd::TunerK => {
            client
                .post(format!("{}/tuner/k", base_url))
                .send()
                .map(|_| ())
                .map_err(|e| e.to_string())
        }
        Rf2kCmd::DriveUp => {
            client
                .put(format!("{}/drive", base_url))
                .json(&serde_json::json!({"delta": 1}))
                .send()
                .map(|_| ())
                .map_err(|e| e.to_string())
        }
        Rf2kCmd::DriveDown => {
            client
                .put(format!("{}/drive", base_url))
                .json(&serde_json::json!({"delta": -1}))
                .send()
                .map(|_| ())
                .map_err(|e| e.to_string())
        }
        Rf2kCmd::SetHighPower(high) => {
            client
                .put(format!("{}/debug/high-power", base_url))
                .json(&serde_json::json!({"high": *high}))
                .send()
                .map(|_| ())
                .map_err(|e| e.to_string())
        }
        Rf2kCmd::SetTuner6m(enabled) => {
            client
                .put(format!("{}/debug/tuner-6m", base_url))
                .json(&serde_json::json!({"enabled": *enabled}))
                .send()
                .map(|_| ())
                .map_err(|e| e.to_string())
        }
        Rf2kCmd::SetBandGap(allowed) => {
            client
                .put(format!("{}/debug/band-gap", base_url))
                .json(&serde_json::json!({"allowed": *allowed}))
                .send()
                .map(|_| ())
                .map_err(|e| e.to_string())
        }
        Rf2kCmd::FrqDelayUp => {
            client
                .put(format!("{}/debug/frq-delay", base_url))
                .json(&serde_json::json!({"delta": 1}))
                .send()
                .map(|_| ())
                .map_err(|e| e.to_string())
        }
        Rf2kCmd::FrqDelayDown => {
            client
                .put(format!("{}/debug/frq-delay", base_url))
                .json(&serde_json::json!({"delta": -1}))
                .send()
                .map(|_| ())
                .map_err(|e| e.to_string())
        }
        Rf2kCmd::AutotuneThresholdUp => {
            client
                .put(format!("{}/debug/autotune-threshold", base_url))
                .json(&serde_json::json!({"delta": 0.2}))
                .send()
                .map(|_| ())
                .map_err(|e| e.to_string())
        }
        Rf2kCmd::AutotuneThresholdDown => {
            client
                .put(format!("{}/debug/autotune-threshold", base_url))
                .json(&serde_json::json!({"delta": -0.2}))
                .send()
                .map(|_| ())
                .map_err(|e| e.to_string())
        }
        Rf2kCmd::DacAlcUp => {
            client
                .put(format!("{}/debug/dac-alc", base_url))
                .json(&serde_json::json!({"delta": 10}))
                .send()
                .map(|_| ())
                .map_err(|e| e.to_string())
        }
        Rf2kCmd::DacAlcDown => {
            client
                .put(format!("{}/debug/dac-alc", base_url))
                .json(&serde_json::json!({"delta": -10}))
                .send()
                .map(|_| ())
                .map_err(|e| e.to_string())
        }
        Rf2kCmd::ZeroFRAM => {
            client
                .post(format!("{}/debug/zero-fram", base_url))
                .send()
                .map(|_| ())
                .map_err(|e| e.to_string())
        }
        Rf2kCmd::SetDriveConfig(change) => {
            let cfg_result = fetch_drive_config(client, base_url);
            if let Ok(mut dc) = cfg_result {
                dc.apply(*change);
                client
                    .put(format!("{}/drive/config", base_url))
                    .json(&dc)
                    .send()
                    .map(|_| ())
                    .map_err(|e| e.to_string())
            } else {
                Err("Failed to fetch current drive config".to_string())
            }
        }
    };

    match result {
        Ok(()) => info!("RF2K-S command {:?} sent", cmd_name(cmd)),
        Err(e) => warn!("RF2K-S command {:?} failed: {}", cmd_name(cmd), e),
    }
}

fn cmd_name(cmd: &Rf2kCmd) -> &'static str {
    match cmd {
        Rf2kCmd::SetOperate(true) => "Operate",
        Rf2kCmd::SetOperate(false) => "Standby",
        Rf2kCmd::Tune => "Tune",
        Rf2kCmd::SetAntenna { .. } => "SetAntenna",
        Rf2kCmd::ErrorReset => "ErrorReset",
        Rf2kCmd::Close => "Close",
        Rf2kCmd::TunerMode(_) => "TunerMode",
        Rf2kCmd::TunerBypass(_) => "TunerBypass",
        Rf2kCmd::TunerReset => "TunerReset",
        Rf2kCmd::TunerStore => "TunerStore",
        Rf2kCmd::TunerLUp => "TunerLUp",
        Rf2kCmd::TunerLDown => "TunerLDown",
        Rf2kCmd::TunerCUp => "TunerCUp",
        Rf2kCmd::TunerCDown => "TunerCDown",
        Rf2kCmd::TunerK => "TunerK",
        Rf2kCmd::DriveUp => "DriveUp",
        Rf2kCmd::DriveDown => "DriveDown",
        Rf2kCmd::SetHighPower(_) => "SetHighPower",
        Rf2kCmd::SetTuner6m(_) => "SetTuner6m",
        Rf2kCmd::SetBandGap(_) => "SetBandGap",
        Rf2kCmd::FrqDelayUp => "FrqDelayUp",
        Rf2kCmd::FrqDelayDown => "FrqDelayDown",
        Rf2kCmd::AutotuneThresholdUp => "AutotuneThresholdUp",
        Rf2kCmd::AutotuneThresholdDown => "AutotuneThresholdDown",
        Rf2kCmd::DacAlcUp => "DacAlcUp",
        Rf2kCmd::DacAlcDown => "DacAlcDown",
        Rf2kCmd::ZeroFRAM => "ZeroFRAM",
        Rf2kCmd::SetDriveConfig(_) => "SetDriveConfig",
    }
}

// --- Parsing helpers ---

fn parse_u16(v: &serde_json::Value) -> u16 {
    match v {
        serde_json::Value::Number(n) => n.as_f64().unwrap_or(0.0) as u16,
        _ => 0,
    }
}

fn parse_f64_x10(v: &serde_json::Value) -> u16 {
    match v {
        serde_json::Value::Number(n) => (n.as_f64().unwrap_or(0.0) * 10.0) as u16,
        _ => 0,
    }
}

fn parse_f64_x100(v: &serde_json::Value) -> u16 {
    match v {
        serde_json::Value::Number(n) => (n.as_f64().unwrap_or(1.0) * 100.0) as u16,
        _ => 100,
    }
}

/// Map band meter values to index: [160,80,60,40,30,20,17,15,12,10,6]
fn parse_band(v: &serde_json::Value) -> u8 {
    let meters = match v {
        serde_json::Value::Number(n) => n.as_u64().unwrap_or(0) as u16,
        _ => 0,
    };
    // The index is the position in the one band list (build 205); an
    // unknown band reads as 0, as it always did.
    let name = format!("{meters}m");
    sdr_remote_core::rf2k_drive::BAND_NAMES.iter().position(|b| *b == name).unwrap_or(0) as u8
}

fn parse_tuner_mode(mode: &str) -> u8 {
    match mode {
        "OFF" => 0,
        "BYPASS" => 1,
        "MANUAL" => 2,
        "AUTO_TUNING" => 3,
        "AUTO" => 4,
        "AUTO_TUNING_FROM_AUTO" => 5,
        _ => 0,
    }
}

// RF2K-S error states from data.py ErrorState enum
// The REST API returns str(ErrorState.XXX) which uses the custom __str__ method,
// producing human-readable strings like "High SWR", "Overheating", etc.
fn parse_error_state(status_str: &str, s: &mut Rf2kStatus) {
    let (code, text) = match status_str {
        "" => (0, ""),
        "High Antenna Reflection" => (1, "HIGH ANTENNA REFLECTION"),
        "High Current" => (2, "HIGH CURRENT"),
        "High Input Power" => (3, "HIGH INPUT POWER"),
        "Severe Error LPF" => (4, "SEVERE ERROR LPF"),
        "Wrong Frequency" => (5, "WRONG FREQUENCY"),
        "No internal high voltage" => (6, "NO INTERNAL HV"),
        "Overheating" => (7, "OVERHEATING"),
        // NOT_TUNED (8) has no __str__ override, returns "" - indistinguishable from NONE
        "High Output Power" => (9, "HIGH OUTPUT POWER"),
        "High SWR" => (10, "HIGH SWR"),
        other => {
            // Unknown error string - treat as error so Reset button enables
            if !other.is_empty() {
                warn!("RF2K-S unknown error state string: {:?}", other);
                (99, other)
            } else {
                (0, "")
            }
        }
    };
    s.error_state = code;
    s.error_text = text.to_string();
}

fn fetch_debug(client: &reqwest::blocking::Client, base_url: &str) -> Result<DebugResponse, String> {
    get_json(client, &format!("{}/debug", base_url))
}

fn fetch_drive_config(client: &reqwest::blocking::Client, base_url: &str) -> Result<DriveConfigResponse, String> {
    get_json(client, &format!("{}/drive/config", base_url))
}

fn apply_debug(s: &mut Rf2kStatus, dbg: DebugResponse) {
    s.bias_pct_x10 = dbg.bias_pct.map(|v| (v * 10.0) as u16).unwrap_or(0);
    s.psu_source = dbg.psu_source.and_then(|v| v.as_u64()).unwrap_or(0) as u8;
    s.uptime_s = dbg.uptime_s.unwrap_or(0);
    s.tx_time_s = dbg.tx_time_s.unwrap_or(0);
    s.error_count = dbg.error_count.unwrap_or(0);
    s.error_history = dbg.error_history.map(|v| {
        v.into_iter().map(|e| (e.time, e.error)).collect()
    }).unwrap_or_default();
    s.storage_bank = dbg.storage_bank.and_then(|v| v.as_u64()).unwrap_or(0) as u16;
    s.hw_revision = dbg.hw_revision.unwrap_or_default();
    s.frq_delay = dbg.frq_delay.and_then(|v| v.as_u64()).unwrap_or(0) as u16;
    s.autotune_threshold_x10 = dbg.autotune_threshold.map(|v| (v * 10.0) as u16).unwrap_or(0);
    s.dac_alc = dbg.dac_alc.and_then(|v| v.as_u64()).unwrap_or(0) as u16;
    s.high_power = dbg.high_power.unwrap_or(false);
    s.tuner_6m = dbg.tuner_6m.unwrap_or(false);
    s.band_gap_allowed = dbg.band_gap_allowed.unwrap_or(false);
    s.controller_version = dbg.controller_version.unwrap_or(0);
}

fn apply_drive_config(s: &mut Rf2kStatus, dc: &mut DriveConfigResponse) {
    use sdr_remote_core::rf2k_drive::{BANDS, CATEGORY_NAMES};
    for (category, row) in s.drive_config.iter_mut().enumerate() {
        let from_pi = dc.row_mut(category as u8);
        // A shorter row leaves the last cells as they were, and a save into
        // one of them is dropped by `SetDriveConfig` - both silent. Not seen
        // from a real Pi; said aloud if it ever is.
        if from_pi.len() != BANDS {
            warn!(
                "RF2K-S drive config: {} has {} bands, expected {}",
                CATEGORY_NAMES[category],
                from_pi.len(),
                BANDS
            );
        }
        for (cell, &v) in row.iter_mut().zip(from_pi.iter()) {
            *cell = v;
        }
    }
}

/// Format RF2K status as CSV labels for network transmission.
/// Format: operate,ptt,band,freq_khz,temp_x10,volt_x10,curr_x10,fwd_w,ref_w,swr_x100,
///         max_fwd,max_ref,max_swr,error_state,ant_type,ant_nr,
///         tuner_mode,tuner_setup,l_nh,c_pf,tuner_freq_khz,seg_khz,
///         drive_w,modulation,max_power_w,error_text,device_name
/// Format: operate,ptt,band,freq_khz,temp_x10,volt_x10,curr_x10,fwd_w,ref_w,swr_x100,
///         max_fwd,max_ref,max_swr,error_state,ant_type,ant_nr,
///         tuner_mode,tuner_setup,l_nh,c_pf,tuner_freq_khz,seg_khz,
///         drive_w,modulation,max_power_w,error_text,device_name
/// NOTE: active flag [27] is appended by network.rs, debug fields [28+] by debug_labels_string()
pub fn status_labels_string(status: &Rf2kStatus) -> String {
    format!(
        "{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{}",
        if status.operate { 1 } else { 0 },
        if status.ptt { 1 } else { 0 },
        status.band,
        status.frequency_khz,
        status.temperature_x10,
        status.voltage_x10,
        status.current_x10,
        status.forward_w,
        status.reflected_w,
        status.swr_x100,
        status.max_forward_w,
        status.max_reflected_w,
        status.max_swr_x100,
        status.error_state,
        status.antenna_type,
        status.antenna_number,
        status.tuner_mode,
        status.tuner_setup,
        status.tuner_l_nh,
        status.tuner_c_pf,
        status.tuner_freq_khz,
        status.segment_size_khz,
        status.drive_w,
        status.modulation,
        status.max_power_w,
        status.error_text,
        status.device_name,
    )
}

/// Debug + drive config fields, appended after the active flag [27].
/// Returns ",field28,field29,...,field46" (leading comma included).
pub fn debug_labels_string(status: &Rf2kStatus) -> String {
    if !status.debug_available {
        return String::new();
    }
    let error_hist: String = status.error_history.iter()
        .map(|(t, e)| format!("{}={}", t, e))
        .collect::<Vec<_>>()
        .join(";");
    // Fields 44-46 in row order, as one piece, so the rows cannot change
    // places here.
    let drive_rows = sdr_remote_core::rf2k_drive::to_wire(&status.drive_config).join(",");
    format!(
        ",{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{}",
        if status.debug_available { 1 } else { 0 },    // 28
        status.bias_pct_x10,                            // 29
        status.psu_source,                              // 30
        status.uptime_s,                                // 31
        status.tx_time_s,                               // 32
        status.error_count,                             // 33
        error_hist,                                     // 34
        status.storage_bank,                            // 35
        status.hw_revision,                             // 36
        status.frq_delay,                               // 37
        status.autotune_threshold_x10,                  // 38
        status.dac_alc,                                 // 39
        if status.high_power { 1 } else { 0 },         // 40
        if status.tuner_6m { 1 } else { 0 },           // 41
        if status.band_gap_allowed { 1 } else { 0 },   // 42
        status.controller_version,                      // 43
        drive_rows,                                     // 44, 45, 46
    )
}

/// Band index to name
pub fn band_name(band: u8) -> &'static str {
    sdr_remote_core::rf2k_drive::BAND_NAMES.get(band as usize).copied().unwrap_or("?")
}

/// Tuner mode index to name
pub fn tuner_mode_name(mode: u8) -> &'static str {
    match mode {
        0 => "OFF",
        1 => "BYP",
        2 => "MAN",
        3 => "TUNING",
        4 => "AUTO",
        5 => "AUTO",
        _ => "?",
    }
}

// ============================================================================
// Drive-restore observability (passive observer)
// ----------------------------------------------------------------------------
// Watches RF2K-S operate-mode transitions against the Thetis-side ZZPC drive
// percentage (shared via `Arc<AtomicU8>`). Purely observational - emits
// transition-only log lines. A `RESTORE FAILED` WARN line is the key signal:
// it means the external restore flow (RF2K-S firmware <-> Thetis CAT) did NOT
// bring the drive back to its pre-operate value within the timeout window.
// ============================================================================

/// Observer timeout: how long after an operate-mode transition we wait for
/// the expected ZZPC movement before declaring a timeout.
const DRIVE_OBSERVER_TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Rf2kDriveState {
    Standby,
    StandbyToOperate,
    Operate,
    OperateToStandby,
}

#[derive(Debug, Clone, Copy)]
pub(crate) enum Rf2kDriveEvent {
    Rf2kOperateModeChanged { new_mode: Rf2kMode, observed_zzpc: u8 },
    ZzpcObserved { value: u8 },
    Tick { now: Instant },
}

/// Observer context. Callers feed events through `next_drive_state`; the
/// caller is responsible for updating `transition_start`, `saved_drive` and
/// `last_known_zzpc` after each call (the pure function cannot mutate its
/// own context).
#[derive(Debug, Clone)]
pub(crate) struct DriveObserverCtx {
    pub transition_start: Option<Instant>,
    pub saved_drive: Option<u8>,
    pub last_known_zzpc: u8,
    pub timeout: Duration,
}

impl DriveObserverCtx {
    pub fn new(timeout: Duration) -> Self {
        Self {
            transition_start: None,
            saved_drive: None,
            last_known_zzpc: 0,
            timeout,
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) enum DriveObserverLog {
    Info(String),
    Warn(String),
    /// Signal to the caller that Thetis failed to restore the pre-Operate
    /// drive on its own (timeout fired after Operate->Standby). Carries the
    /// value to push back via CAT (`ZZPC{value:03};`). The caller is
    /// expected to send it and log an Info line describing the action.
    RestoreActionRequired(u8),
}

/// Pure state-transition function for the drive-restore observer.
///
/// Returns the new state plus an optional log directive to emit when an
/// actual transition (or a relevant timeout) occurs. Callers must update
/// `ctx` based on the return value - specifically:
///
/// - On `Standby -> StandbyToOperate`: set `transition_start=Some(now)` and
///   `saved_drive=Some(observed_zzpc)` from the triggering event.
/// - On `Operate -> OperateToStandby`: set `transition_start=Some(now)`.
///   `saved_drive` is preserved from the earlier Standby->StandbyToOperate.
/// - On any transition back to `Standby` or `Operate`: clear
///   `transition_start=None`.
/// - Every `ZzpcObserved { value }` event: update `last_known_zzpc=value`.
pub(crate) fn next_drive_state(
    current: Rf2kDriveState,
    event: Rf2kDriveEvent,
    ctx: &DriveObserverCtx,
) -> (Rf2kDriveState, Option<DriveObserverLog>) {
    use Rf2kDriveEvent::*;
    use Rf2kDriveState::*;

    match (current, event) {
        // ── Standby: watch for RF2K-S entering OPERATE ──────────────────
        (
            Standby,
            Rf2kOperateModeChanged { new_mode: Rf2kMode::Operate, observed_zzpc },
        ) => (
            StandbyToOperate,
            Some(DriveObserverLog::Info(format!(
                "RF2K drive: transition STANDBY\u{2192}OPERATE, last ZZPC={}%",
                observed_zzpc
            ))),
        ),
        (Standby, _) => (Standby, None),

        // ── StandbyToOperate: wait for ZZPC drop or timeout ────────────
        (StandbyToOperate, ZzpcObserved { value })
            if Some(value) != ctx.saved_drive =>
        {
            let saved = ctx.saved_drive.unwrap_or(0);
            let delta_ms = ctx
                .transition_start
                .map(|t| t.elapsed().as_millis() as u64)
                .unwrap_or(0);
            (
                Operate,
                Some(DriveObserverLog::Info(format!(
                    "RF2K drive: observed Thetis ZZPC drop {}%\u{2192}{}% after operate (\u{0394}={}ms)",
                    saved, value, delta_ms
                ))),
            )
        }
        (StandbyToOperate, ZzpcObserved { .. }) => (StandbyToOperate, None),
        (StandbyToOperate, Tick { now }) => {
            if let Some(start) = ctx.transition_start {
                if now.duration_since(start) >= ctx.timeout {
                    return (
                        Operate,
                        Some(DriveObserverLog::Warn(format!(
                            "RF2K drive: no ZZPC change seen after STANDBY\u{2192}OPERATE (kept at {}%)",
                            ctx.saved_drive.unwrap_or(0)
                        ))),
                    );
                }
            }
            (StandbyToOperate, None)
        }
        // Rare: operate-mode flaps back to Standby before first drive change
        // was observed. Treat as start of a restore-watch window so we still
        // capture the edge case.
        (
            StandbyToOperate,
            Rf2kOperateModeChanged { new_mode: Rf2kMode::Standby, observed_zzpc },
        ) => (
            OperateToStandby,
            Some(DriveObserverLog::Info(format!(
                "RF2K drive: rapid cycle STANDBY\u{2192}OPERATE\u{2192}STANDBY, ZZPC={}%, expected restore to {}%",
                observed_zzpc,
                ctx.saved_drive.unwrap_or(0)
            ))),
        ),
        (StandbyToOperate, Rf2kOperateModeChanged { new_mode: Rf2kMode::Operate, .. }) => {
            (StandbyToOperate, None)
        }

        // ── Operate: stable state, watch for STANDBY transition ─────────
        (
            Operate,
            Rf2kOperateModeChanged { new_mode: Rf2kMode::Standby, observed_zzpc },
        ) => {
            let saved = ctx.saved_drive.unwrap_or(0);
            (
                OperateToStandby,
                Some(DriveObserverLog::Info(format!(
                    "RF2K drive: transition OPERATE\u{2192}STANDBY, current ZZPC={}%, expected restore to {}%",
                    observed_zzpc, saved
                ))),
            )
        }
        (Operate, _) => (Operate, None),

        // ── OperateToStandby: watch for restore match or timeout ────────
        (OperateToStandby, ZzpcObserved { value }) => {
            if Some(value) == ctx.saved_drive {
                let saved = ctx.saved_drive.unwrap_or(0);
                let delta_ms = ctx
                    .transition_start
                    .map(|t| t.elapsed().as_millis() as u64)
                    .unwrap_or(0);
                (
                    Standby,
                    Some(DriveObserverLog::Info(format!(
                        "RF2K drive: restore OK, Thetis ZZPC={}% matches saved {}% (\u{0394}={}ms)",
                        value, saved, delta_ms
                    ))),
                )
            } else {
                (OperateToStandby, None)
            }
        }
        (OperateToStandby, Tick { now }) => {
            if let Some(start) = ctx.transition_start {
                if now.duration_since(start) >= ctx.timeout {
                    // If no snapshot is available (rare: first-ever
                    // Operate-cycle after a fresh install, or a manual
                    // config-reset) the safe action is NOT to push the
                    // observer's default `0` - that would actively zero
                    // Thetis' drive level. Just warn and stay in Standby.
                    return match ctx.saved_drive {
                        Some(v) => (Standby, Some(DriveObserverLog::RestoreActionRequired(v))),
                        None => (
                            Standby,
                            Some(DriveObserverLog::Warn(
                                "RF2K drive: no saved pre-Operate snapshot, cannot restore; skipping".to_string()
                            )),
                        ),
                    };
                }
            }
            (OperateToStandby, None)
        }
        (OperateToStandby, Rf2kOperateModeChanged { .. }) => (OperateToStandby, None),
    }
}

/// Mutable observer state tracked by the caller (rf2k poll loop).
struct DriveObserverState {
    state: Rf2kDriveState,
    ctx: DriveObserverCtx,
    prev_operate: bool,
    prev_zzpc: u8,
    /// `true` once we have seen the first poll so we do not emit spurious
    /// operate-transition events before the initial state is known.
    initialized: bool,
    /// `Some(v)` when the observer has decided Thetis failed to restore the
    /// pre-Operate drive on its own (timeout after Operate->Standby) and is
    /// asking the caller to push ZZPC{v} via CAT. Cleared by the caller
    /// after one successful send. Without this fallback the pre-Operate
    /// drive is permanently lost after a host-restart that orphaned the
    /// in-memory snapshot but left the PA in Operate.
    pending_restore: Option<u8>,
}

impl DriveObserverState {
    fn new() -> Self {
        // Load persisted pre-Operate drive from config so a TL2-server
        // restart while the PA is in Operate still has the snapshot needed
        // to restore on the next Standby transition.
        let saved_from_disk = crate::config::load().rf2k_saved_drive;
        let mut ctx = DriveObserverCtx::new(DRIVE_OBSERVER_TIMEOUT);
        ctx.saved_drive = saved_from_disk;
        if let Some(v) = saved_from_disk {
            info!("RF2K drive: loaded persisted pre-Operate snapshot = {}%", v);
        }
        Self {
            state: Rf2kDriveState::Standby,
            ctx,
            prev_operate: false,
            prev_zzpc: 0,
            initialized: false,
            pending_restore: None,
        }
    }

    /// Feed a single event through the state machine, update `ctx`, and emit
    /// the transition log if any.
    fn process(&mut self, event: Rf2kDriveEvent) {
        let old_state = self.state;
        let (new_state, log) = next_drive_state(old_state, event, &self.ctx);

        // Update ctx based on event kind (always)
        if let Rf2kDriveEvent::ZzpcObserved { value } = event {
            self.ctx.last_known_zzpc = value;
        }

        // Update ctx based on transition (only when state changed)
        if new_state != old_state {
            match (old_state, new_state) {
                (Rf2kDriveState::Standby, Rf2kDriveState::StandbyToOperate) => {
                    self.ctx.transition_start = Some(Instant::now());
                    if let Rf2kDriveEvent::Rf2kOperateModeChanged { observed_zzpc, .. } = event {
                        self.ctx.saved_drive = Some(observed_zzpc);
                        // Persist immediately so the snapshot survives a
                        // host-restart while the PA stays in Operate.
                        crate::config::save_saved_drive(crate::pa_policy::PA_RF2K, Some(observed_zzpc));
                    }
                }
                (Rf2kDriveState::Operate, Rf2kDriveState::OperateToStandby) => {
                    self.ctx.transition_start = Some(Instant::now());
                    // saved_drive preserved from earlier Standby->StandbyToOperate
                }
                (_, Rf2kDriveState::Standby) | (_, Rf2kDriveState::Operate) => {
                    self.ctx.transition_start = None;
                }
                _ => {}
            }
        }

        // Emit log if any
        if let Some(log) = log {
            match log {
                DriveObserverLog::Info(s) => info!("{}", s),
                DriveObserverLog::Warn(s) => warn!("{}", s),
                DriveObserverLog::RestoreActionRequired(v) => {
                    warn!(
                        "RF2K drive: Thetis did not restore (last ZZPC={}%), pushing saved {}% via CAT",
                        self.ctx.last_known_zzpc, v
                    );
                    self.pending_restore = Some(v);
                }
            }
        }
        self.state = new_state;
    }

    /// Caller consumes any outstanding restore request. Returns the value to
    /// push via CAT (`ZZPC{value:03};`); the field is cleared atomically so
    /// the same restore is never sent twice.
    fn take_pending_restore(&mut self) -> Option<u8> {
        self.pending_restore.take()
    }

    /// Called once per poll tick. Compares latest polled values against the
    /// previous snapshot and generates the appropriate events.
    fn tick(&mut self, current_operate: bool, current_zzpc: u8) {
        if !self.initialized {
            self.prev_operate = current_operate;
            self.prev_zzpc = current_zzpc;
            self.ctx.last_known_zzpc = current_zzpc;
            self.state = if current_operate { Rf2kDriveState::Operate } else { Rf2kDriveState::Standby };
            self.initialized = true;
            // Boot diagnostics: PA already in Operate at first poll AND no
            // persisted pre-Operate snapshot to restore from. Next Standby
            // transition will warn-and-skip (RestoreActionRequired::None
            // branch) so operator knows why the drive stays at the current
            // PA-drive level.
            if current_operate && self.ctx.saved_drive.is_none() {
                warn!(
                    "RF2K drive: PA in Operate at startup but no pre-Operate snapshot available - \
                     next Standby will skip restore (drive stays at {}%)",
                    current_zzpc
                );
            }
            return;
        }

        // Emit operate-mode-change event first so saved_drive gets the
        // pre-transition ZZPC, before any ZzpcObserved updates.
        if current_operate != self.prev_operate {
            self.process(Rf2kDriveEvent::Rf2kOperateModeChanged {
                new_mode: if current_operate { Rf2kMode::Operate } else { Rf2kMode::Standby },
                observed_zzpc: self.prev_zzpc,
            });
        }
        if current_zzpc != self.prev_zzpc {
            self.process(Rf2kDriveEvent::ZzpcObserved { value: current_zzpc });
        }
        // Always tick for timeout detection
        self.process(Rf2kDriveEvent::Tick { now: Instant::now() });

        self.prev_operate = current_operate;
        self.prev_zzpc = current_zzpc;
    }
}

// ============================================================================
// Tests (pure state machine only)
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// No way to another antenna goes round the transmit check: the command is made in one place
    /// and looked at once more where it is sent.
    #[test]
    fn no_antenna_switch_while_something_transmits() {
        let amplifier = |forward_w| Rf2kStatus { connected: true, forward_w, ..Rf2kStatus::default() };
        for (on_the_air, watts, may) in [(false, 0, true), (true, 0, false), (false, 29, true), (false, 30, false), (true, 500, false)] {
            assert_eq!(antenna_may_switch(on_the_air, &amplifier(watts)), may, "{on_the_air} {watts}");
        }
        assert!(!antenna_may_switch(false, &Rf2kStatus { connected: false, ..amplifier(0) }), "it does not answer");
        let (cmd_tx, sent) = mpsc::channel();
        let r = Rf2k { cmd_tx, status: Arc::new(Mutex::new(amplifier(0))), air: Arc::default() };
        for _ in 0..2 {
            r.air().note(true);
            assert!(!r.request_antenna(0, 2, "client") && sent.try_recv().is_err(), "transmitting");
            r.air().note(false);
            r.status.lock().unwrap().forward_w = 30;
            assert!(!r.request_antenna(1, 1, "client") && sent.try_recv().is_err(), "power through it");
            r.status.lock().unwrap().forward_w = 0;
            r.status.lock().unwrap().connected = false;
            assert!(!r.request_antenna(1, 1, "client") && sent.try_recv().is_err(), "it does not answer");
            r.status.lock().unwrap().connected = true;
            assert!(r.request_antenna(1, 1, "client"));
            assert!(matches!(sent.try_recv(), Ok(Rf2kCmd::SetAntenna { antenna_type: 1, number: 1 })));
        }
        let code = |src: &str| src.split("mod tests {").next().unwrap().replace("\r\n", "\n");
        let (rf2k, network, screen) = (code(include_str!("rf2k.rs")), include_str!("network.rs").replace("\r\n", "\n"), include_str!("ui/rf2k.rs"));
        assert_eq!(rf2k.matches("send_command(Rf2kCmd::SetAntenna {").count(), 1);
        assert_eq!(network.matches("SetAntenna").count() + screen.matches("SetAntenna").count(), 0, "only through request_antenna");
        assert_eq!(screen.matches(".request_antenna(").count(), 2);
        // The client's way reads the air itself, right before it asks; the loop keeps it for the rest.
        let client = network.find("rf2k_ref.air().note(on_the_air);").unwrap();
        assert!(network[..client].trim_end().ends_with("let on_the_air = self.ptt.lock().await.tx_now().on_the_air();"));
        assert!(network[client..].find("rf2k_ref.request_antenna(").unwrap() < 900);
        assert_eq!(rf2k.matches("put_antenna(").count(), 2, "itself and the thread, through antenna_now");
        assert_eq!(rf2k.matches("/antennas/active\", base_url))\n        .json").count(), 1);
    }

    /// The last look at a command: not sent while the air, the amplifier itself or its own tune
    /// says transmitting, nor while it does not answer. Twice.
    #[test]
    fn an_antenna_waiting_behind_a_slow_answer_is_looked_at_again() {
        use std::cell::Cell;
        let free = Cell::new(true);
        let sent = Cell::new(0);
        let send = || {
            sent.set(sent.get() + 1);
            Ok(())
        };
        let idle = Rf2kStatus { connected: true, ..Rf2kStatus::default() };
        for pass in 1..=2 {
            free.set(false);
            assert!(!antenna_now((0, 2), false, || free.get(), &idle, send), "transmitting began");
            free.set(true);
            assert!(!antenna_now((0, 2), true, || free.get(), &idle, send), "its own tune carrier");
            assert!(!antenna_now((0, 2), false, || free.get(), &Rf2kStatus { forward_w: 30, ..idle.clone() }, send), "power");
            assert!(!antenna_now((0, 2), false, || free.get(), &Rf2kStatus { connected: false, ..idle.clone() }, send), "no answer");
            assert_eq!(sent.get(), pass - 1, "nothing went out");
            assert!(antenna_now((1, 1), false, || free.get(), &idle, send));
            assert_eq!(sent.get(), pass);
            assert!(!antenna_now((1, 1), false, || free.get(), &idle, || Err("409".into())), "a refusal of the amplifier is no switch");
        }
    }

    /// The real thread with the real HTTP and the real transmitter state, though the loop's own
    /// note says receive all along: of antennas 1 to 6 only those asked in receive, with the
    /// amplifier answering, reach it. Each is handled before the state changes again: the thread
    /// has polled twice since.
    #[test]
    fn the_thread_reads_the_air_before_it_sends() {
        use crate::ptt::PttController;
        use std::io::{Read, Write};
        use std::sync::atomic::{AtomicBool, AtomicU32};
        let v = r#"{"value": 0, "max_value": 0, "unit": ""}"#;
        let all = format!(
            r#"{{"temperature": {v}, "voltage": {v}, "current": {v}, "forward": {v}, "reflected": {v}, "swr": {v}, "band": {v}, "frequency": {v},
                "status": "", "mode": "AUTO", "type": "INTERNAL", "number": 1, "operate_mode": "STANDBY", "has_drive": false, "drive_power": 0,
                "ssb": [], "am": [], "cont": []}}"#
        );
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap().to_string();
        let (puts, polls, answers) = (Arc::new(Mutex::new(Vec::<String>::new())), Arc::new(AtomicU32::new(0)), Arc::new(AtomicBool::new(true)));
        let (puts2, polls2, answers2) = (puts.clone(), polls.clone(), answers.clone());
        std::thread::spawn(move || {
            for s in listener.incoming() {
                let Ok(mut s) = s else { return };
                let _ = s.set_read_timeout(Some(Duration::from_secs(5)));
                let mut buf = [0u8; 2048];
                let mut got = String::new();
                while let Ok(n) = s.read(&mut buf) {
                    got.push_str(&String::from_utf8_lossy(&buf[..n]));
                    let whole = got.split_once("\r\n\r\n").is_some_and(|(head, body)| !head.starts_with("PUT") || !body.is_empty());
                    if n == 0 || whole {
                        break;
                    }
                }
                if got.starts_with("GET /power") {
                    polls2.fetch_add(1, Ordering::SeqCst);
                }
                let mut code = if answers2.load(Ordering::SeqCst) { "200 OK" } else { "503 Busy" };
                if got.starts_with("PUT /antennas/active") {
                    let body = got.split_once("\r\n\r\n").unwrap().1.to_string();
                    if body.contains("\"number\":9") {
                        code = "409 Conflict";
                    } else {
                        puts2.lock().unwrap().push(body);
                    }
                }
                let _ = s.write_all(format!("HTTP/1.1 {code}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{all}", all.len()).as_bytes());
            }
        });
        let r = Rf2k::new(&addr, None, None);
        let polled_twice = || {
            let (from, until) = (polls.load(Ordering::SeqCst), Instant::now() + Duration::from_secs(20));
            while polls.load(Ordering::SeqCst) < from + 2 {
                assert!(Instant::now() < until, "the thread stands still");
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        let ptt = Arc::new(tokio::sync::Mutex::new(PttController::new_tci(None, None)));
        r.air().read_from(Arc::downgrade(&ptt));
        polled_twice();
        polled_twice();
        for first in [1u8, 4] {
            ptt.blocking_lock().transmit_for_test(true);
            assert!(r.request_antenna(0, first, "test"), "the loop's note still says receive");
            polled_twice();
            ptt.blocking_lock().transmit_for_test(false);
            assert!(r.request_antenna(0, first + 1, "test"));
            polled_twice();
            // One poll without an answer: what it last said of itself is old.
            answers.store(false, Ordering::SeqCst);
            polls.fetch_add(0, Ordering::SeqCst);
            let from = polls.load(Ordering::SeqCst);
            while polls.load(Ordering::SeqCst) == from {
                std::thread::sleep(Duration::from_millis(1));
            }
            r.send_command(Rf2kCmd::SetAntenna { antenna_type: 0, number: first + 2 });
            polled_twice();
            answers.store(true, Ordering::SeqCst);
            polled_twice();
            polled_twice();
        }
        let sent: Vec<bool> = (1..=6).map(|n| puts.lock().unwrap().iter().any(|b| b.contains(&format!("\"number\":{n}")))).collect();
        assert_eq!((sent, puts.lock().unwrap().len()), (vec![false, true, false, false, true, false], 2));
        // A refusal of the amplifier is an error, not a switch.
        let client = reqwest::blocking::Client::new();
        assert!(put_antenna(&client, &format!("http://{addr}"), 0, 9).is_err());
        assert!(put_antenna(&client, &format!("http://{addr}"), 0, 1).is_ok());
    }

    /// The Pi names its rows; the row order is `rf2k_drive`'s. `row_mut` is
    /// where they meet, and this ties it to `CATEGORY_NAMES`.
    #[test]
    fn the_pis_row_names_follow_the_shared_order() {
        use sdr_remote_core::rf2k_drive::{CATEGORY_NAMES, ROWS};
        let json = format!(
            r#"{{"{}": [10], "{}": [20], "{}": [30]}}"#,
            CATEGORY_NAMES[0].to_lowercase(),
            CATEGORY_NAMES[1].to_lowercase(),
            CATEGORY_NAMES[2].to_lowercase()
        );
        let mut dc: DriveConfigResponse = serde_json::from_str(&json).unwrap();
        for category in 0..ROWS as u8 {
            assert_eq!(dc.row_mut(category)[0], (category + 1) * 10, "row {category} is not {}", CATEGORY_NAMES[category as usize]);
        }
        // And back: what "Save to Pi" puts carries each row under its own
        // name.
        for category in 0..ROWS as u8 {
            dc.row_mut(category)[0] = 100 + category;
        }
        let put = serde_json::to_value(&dc).unwrap();
        for (category, name) in CATEGORY_NAMES.iter().enumerate() {
            assert_eq!(put[name.to_lowercase()][0], 100 + category as u64, "the save writes {name} under another name");
        }
    }

    /// A change from a screen lands in its own row and band of what the save
    /// writes to the Pi, and nowhere else.
    #[test]
    fn a_change_lands_in_its_own_cell_of_the_save() {
        use sdr_remote_core::rf2k_drive::{DriveChange, BANDS, CATEGORY_NAMES, ROWS};
        let zeros = format!("[{}]", vec!["0"; BANDS].join(","));
        let json = format!(
            r#"{{"{}": {zeros}, "{}": {zeros}, "{}": {zeros}}}"#,
            CATEGORY_NAMES[0].to_lowercase(),
            CATEGORY_NAMES[1].to_lowercase(),
            CATEGORY_NAMES[2].to_lowercase()
        );
        for category in 0..ROWS as u8 {
            for band in 0..BANDS as u8 {
                let mut dc: DriveConfigResponse = serde_json::from_str(&json).unwrap();
                dc.apply(DriveChange { category, band, value: 77 });
                let put = serde_json::to_value(&dc).unwrap();
                for (row, name) in CATEGORY_NAMES.iter().enumerate() {
                    for column in 0..BANDS {
                        let expected = if (row, column) == (category as usize, band as usize) { 77 } else { 0 };
                        assert_eq!(put[name.to_lowercase()][column], expected, "change {category},{band} wrote {name} {column}");
                    }
                }
            }
        }
        // A band the Pi's row does not have changes nothing, and neither does
        // a row outside the shared order.
        for change in [
            DriveChange { category: 0, band: BANDS as u8, value: 77 },
            DriveChange { category: ROWS as u8, band: 0, value: 77 },
        ] {
            let mut dc: DriveConfigResponse = serde_json::from_str(&json).unwrap();
            dc.apply(change);
            assert_eq!(
                serde_json::to_value(&dc).unwrap(),
                serde_json::from_str::<serde_json::Value>(&json).unwrap(),
                "{change:?} changed the table"
            );
        }
    }

    /// The Pi reports the band in metres; the index is its place in the one
    /// list, so 40 m is 3 everywhere that names it (build 204-205).
    #[test]
    fn the_band_index_is_the_place_in_the_band_list() {
        for (index, name) in sdr_remote_core::rf2k_drive::BAND_NAMES.iter().enumerate() {
            let metres: u64 = name.trim_end_matches('m').parse().unwrap();
            assert_eq!(parse_band(&serde_json::json!(metres)), index as u8);
            assert_eq!(band_name(index as u8), *name);
        }
        assert_eq!(parse_band(&serde_json::json!(2)), 0);
    }

    fn ctx_with(saved: Option<u8>, last_zzpc: u8, tr_start: Option<Instant>) -> DriveObserverCtx {
        DriveObserverCtx {
            transition_start: tr_start,
            saved_drive: saved,
            last_known_zzpc: last_zzpc,
            timeout: Duration::from_secs(2),
        }
    }

    fn ctx_default() -> DriveObserverCtx {
        DriveObserverCtx::new(Duration::from_secs(2))
    }

    #[test]
    fn standby_to_standby_no_event() {
        let (s, log) = next_drive_state(
            Rf2kDriveState::Standby,
            Rf2kDriveEvent::ZzpcObserved { value: 80 },
            &ctx_default(),
        );
        assert_eq!(s, Rf2kDriveState::Standby);
        assert!(log.is_none());
    }

    #[test]
    fn standby_enters_pre_operate_on_rf2k_operate() {
        let (s, log) = next_drive_state(
            Rf2kDriveState::Standby,
            Rf2kDriveEvent::Rf2kOperateModeChanged {
                new_mode: Rf2kMode::Operate,
                observed_zzpc: 100,
            },
            &ctx_default(),
        );
        assert_eq!(s, Rf2kDriveState::StandbyToOperate);
        match log {
            Some(DriveObserverLog::Info(msg)) => {
                assert!(msg.contains("STANDBY"));
                assert!(msg.contains("OPERATE"));
                assert!(msg.contains("100%"));
            }
            _ => panic!("expected Info log"),
        }
    }

    #[test]
    fn operate_transition_observed_zzpc_drop() {
        let ctx = ctx_with(Some(100), 100, Some(Instant::now()));
        let (s, log) = next_drive_state(
            Rf2kDriveState::StandbyToOperate,
            Rf2kDriveEvent::ZzpcObserved { value: 10 },
            &ctx,
        );
        assert_eq!(s, Rf2kDriveState::Operate);
        match log {
            Some(DriveObserverLog::Info(msg)) => {
                assert!(msg.contains("100%"));
                assert!(msg.contains("10%"));
                assert!(msg.contains("drop"));
            }
            _ => panic!("expected Info log"),
        }
    }

    #[test]
    fn operate_transition_no_zzpc_change_times_out() {
        let start = Instant::now() - Duration::from_millis(2_500);
        let ctx = ctx_with(Some(100), 100, Some(start));
        let (s, log) = next_drive_state(
            Rf2kDriveState::StandbyToOperate,
            Rf2kDriveEvent::Tick { now: Instant::now() },
            &ctx,
        );
        assert_eq!(s, Rf2kDriveState::Operate);
        match log {
            Some(DriveObserverLog::Warn(msg)) => assert!(msg.contains("no ZZPC change")),
            _ => panic!("expected Warn log"),
        }
    }

    #[test]
    fn operate_to_standby_triggers_restore_watch() {
        let ctx = ctx_with(Some(100), 10, None);
        let (s, log) = next_drive_state(
            Rf2kDriveState::Operate,
            Rf2kDriveEvent::Rf2kOperateModeChanged {
                new_mode: Rf2kMode::Standby,
                observed_zzpc: 10,
            },
            &ctx,
        );
        assert_eq!(s, Rf2kDriveState::OperateToStandby);
        match log {
            Some(DriveObserverLog::Info(msg)) => {
                assert!(msg.contains("OPERATE"));
                assert!(msg.contains("STANDBY"));
                assert!(msg.contains("expected restore to 100%"));
            }
            _ => panic!("expected Info log"),
        }
    }

    #[test]
    fn restore_success_on_zzpc_match() {
        let ctx = ctx_with(Some(100), 10, Some(Instant::now()));
        let (s, log) = next_drive_state(
            Rf2kDriveState::OperateToStandby,
            Rf2kDriveEvent::ZzpcObserved { value: 100 },
            &ctx,
        );
        assert_eq!(s, Rf2kDriveState::Standby);
        match log {
            Some(DriveObserverLog::Info(msg)) => {
                assert!(msg.contains("restore OK"));
                assert!(msg.contains("100%"));
            }
            _ => panic!("expected Info log"),
        }
    }

    // The critical edge-case capture.
    #[test]
    fn restore_failure_on_timeout() {
        let start = Instant::now() - Duration::from_millis(2_500);
        let ctx = ctx_with(Some(100), 10, Some(start));
        let (s, log) = next_drive_state(
            Rf2kDriveState::OperateToStandby,
            Rf2kDriveEvent::Tick { now: Instant::now() },
            &ctx,
        );
        assert_eq!(s, Rf2kDriveState::Standby);
        match log {
            Some(DriveObserverLog::RestoreActionRequired(v)) => {
                assert_eq!(v, 100);
            }
            _ => panic!("expected RestoreActionRequired log"),
        }
    }

    #[test]
    fn restore_partial_wrong_value_stays_in_watch() {
        let ctx = ctx_with(Some(100), 50, Some(Instant::now()));
        let (s, log) = next_drive_state(
            Rf2kDriveState::OperateToStandby,
            Rf2kDriveEvent::ZzpcObserved { value: 50 },
            &ctx,
        );
        assert_eq!(s, Rf2kDriveState::OperateToStandby);
        assert!(log.is_none());
    }

    // End-to-end rapid cycle via DriveObserverState.
    #[test]
    fn rapid_operate_standby_cycle_preserves_saved_drive() {
        let mut obs = DriveObserverState::new();
        obs.tick(false, 100); // init: Standby, ZZPC 100
        assert_eq!(obs.state, Rf2kDriveState::Standby);

        obs.tick(true, 100);  // operate on, ZZPC still 100
        assert_eq!(obs.state, Rf2kDriveState::StandbyToOperate);
        assert_eq!(obs.ctx.saved_drive, Some(100));

        obs.tick(true, 10);   // ZZPC drop to 10 - confirms operate
        assert_eq!(obs.state, Rf2kDriveState::Operate);

        obs.tick(false, 10);  // operate off, ZZPC still 10
        assert_eq!(obs.state, Rf2kDriveState::OperateToStandby);
        // saved_drive must still be 100 (from earlier transition)
        assert_eq!(obs.ctx.saved_drive, Some(100));

        obs.tick(false, 100); // ZZPC restored to 100 - restore OK
        assert_eq!(obs.state, Rf2kDriveState::Standby);
    }

    #[test]
    fn multiple_zzpc_observations_during_operate_are_silent() {
        let ctx = ctx_with(Some(100), 12, None);
        for v in [12, 11, 10] {
            let (s, log) = next_drive_state(
                Rf2kDriveState::Operate,
                Rf2kDriveEvent::ZzpcObserved { value: v },
                &ctx,
            );
            assert_eq!(s, Rf2kDriveState::Operate);
            assert!(log.is_none(), "ZZPC drift during Operate must be silent");
        }
    }

    // Caller-side ctx update for last_known_zzpc in Standby.
    #[test]
    fn saved_drive_updates_on_standby_zzpc_via_caller() {
        let mut obs = DriveObserverState::new();
        obs.tick(false, 80); // init
        assert_eq!(obs.ctx.last_known_zzpc, 80);
        obs.tick(false, 60); // drive changed while in Standby
        assert_eq!(obs.state, Rf2kDriveState::Standby);
        assert_eq!(obs.ctx.last_known_zzpc, 60);
    }

    // Extra: rapid-cycle edge case (StandbyToOperate directly back to Standby)
    #[test]
    fn rapid_cycle_operate_and_standby_before_drive_drop() {
        let mut obs = DriveObserverState::new();
        obs.tick(false, 100);
        obs.tick(true, 100);
        assert_eq!(obs.state, Rf2kDriveState::StandbyToOperate);
        // No drive-drop seen, operate flaps back to standby
        obs.tick(false, 100);
        assert_eq!(obs.state, Rf2kDriveState::OperateToStandby);
        // Now ZZPC stays at 100 (saved was 100) - restore "succeeds" immediately
        // when caller sees ZZPC observation equal to saved.
        obs.tick(false, 100); // no ZZPC change, but saved == 100 so ZzpcObserved not emitted
        // State remains OperateToStandby until either match or timeout. No
        // ZZPC event was emitted because current==prev (both 100). That is the
        // desired passive behavior - timeout will eventually fire.
        assert_eq!(obs.state, Rf2kDriveState::OperateToStandby);
    }

    #[test]
    fn observer_uninitialized_first_tick_sets_baseline_silently() {
        let mut obs = DriveObserverState::new();
        assert!(!obs.initialized);
        obs.tick(true, 50); // first tick: operate=true, zzpc=50
        assert!(obs.initialized);
        assert_eq!(obs.state, Rf2kDriveState::Operate);
        assert_eq!(obs.ctx.last_known_zzpc, 50);
    }
}
