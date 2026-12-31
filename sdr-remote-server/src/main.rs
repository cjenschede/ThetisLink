// SPDX-License-Identifier: GPL-2.0-or-later
// A result that must be used and is not: on a queue's sender, a message
// that can be lost without a word (waarborg 11). An error, not a warning.
#![deny(unused_must_use)]

mod amplitec;
mod amplitec_b;
mod antenna_air;
mod audio_loops;
mod audio_stats;
mod buffer_view;
mod config;
mod cw_key_line;
mod cw_playout;
mod mcp2221_debug;
mod mcp2221_scan;
mod mcp2221_yaesu_rotor;
mod mdns;
mod ctun_recenter;
mod dxcluster;
mod exit_signal;
mod macros;
mod network;
mod pa_policy;
mod power_cap;
mod ptt;
mod rf2k;
mod serial_link;
mod serial_ports;
mod usb_identity;
mod session;
mod single_instance;
#[cfg(test)]
mod test_serial;
mod spe_expert;
mod spectrum;
mod tci;
mod iq_queue;
mod queue_report;
mod tx_denial;
mod tx_intake;
mod tx_orphan;
mod tx_recover;
mod tx_arrivals;
#[cfg(any(test, feature = "naspelen"))]
mod tx_replay;
#[cfg(any(test, feature = "naspelen"))]
mod trial;
mod pause_trim;
mod tci_commands;
mod tracked_socket;
mod tci_parser;
mod tci_audio_rate;
mod tuner;
mod yaesu;
mod ultrabeam;
mod rotor;
mod pstrotator;
mod pstrotator_listen;
mod ui;
mod vrx_bridge;
mod vrx_manager;
mod yaesu_rx_gain;

// Server GUI translations (rust-i18n). Base = English (fallback); the user
// picks a language in Settings (persisted as `language=`), applied via set_locale.
rust_i18n::i18n!("locales", fallback = "en");

use std::collections::VecDeque;

/// Load smart auto-null steps from diversity-smart.txt next to the server executable.
pub fn load_smart_steps_server() -> Vec<(Vec<f32>, bool)> {
    let path = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("diversity-smart.txt")));
    let path = match path {
        Some(p) => p,
        None => return Vec::new(),
    };
    let content = match std::fs::read_to_string(&path) {
        Ok(c) => c,
        Err(_) => return Vec::new(),
    };
    let mut steps = Vec::new();
    for line in content.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') { continue; }
        let is_phase = line.starts_with('P') || line.starts_with('p');
        let is_gain = line.starts_with('G') || line.starts_with('g');
        if !is_phase && !is_gain { continue; }
        let offsets: Vec<f32> = line[1..].split_whitespace()
            .filter_map(|s| s.parse().ok())
            .collect();
        if !offsets.is_empty() {
            steps.push((offsets, is_phase));
        }
    }
    steps
}

/// Check for smart null mode (A line in diversity-smart.txt)
/// Format: A coarsestep coarsesettle finerange finestep finesettle gainrange gainstep gainsettle
pub fn load_smart_null_params() -> Option<Vec<f32>> {
    let path = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("diversity-smart.txt")));
    let content = std::fs::read_to_string(path?).ok()?;
    for line in content.lines() {
        let line = line.trim();
        if (line.starts_with('A') || line.starts_with('a')) && !line.starts_with('#') {
            let vals: Vec<f32> = line[1..].split_whitespace()
                .filter_map(|s| s.parse().ok())
                .collect();
            if vals.len() >= 8 {
                return Some(vals);
            }
        }
    }
    None
}

/// Check for lag calibration mode (L line in diversity-smart.txt)
pub fn load_smart_lag_cal() -> bool {
    let path = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("diversity-smart.txt")));
    let path = match path { Some(p) => p, None => return false };
    let content = match std::fs::read_to_string(&path) { Ok(c) => c, Err(_) => return false };
    for line in content.lines() {
        let line = line.trim();
        if (line.starts_with('L') || line.starts_with('l')) && !line.starts_with('#') {
            return true;
        }
    }
    false
}

/// Check for fastsweep mode (F line in diversity-smart.txt)
/// Format: F start end step [settle_ms]
/// settle_ms=0 or absent: fast mode (instantaneous signal sample)
/// settle_ms>0: averaging mode (time-domain RMS averaged dBm)
pub fn load_smart_fastsweep() -> Option<(f32, f32, f32, u32, u32)> {
    let path = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("diversity-smart.txt")));
    let content = std::fs::read_to_string(path?).ok()?;
    for line in content.lines() {
        let line = line.trim();
        if (line.starts_with('F') || line.starts_with('f')) && !line.starts_with('#') {
            let vals: Vec<f32> = line[1..].split_whitespace()
                .filter_map(|s| s.parse().ok())
                .collect();
            if vals.len() >= 3 {
                let settle = if vals.len() >= 4 { vals[3] as u32 } else { 0 };
                let meter = if vals.len() >= 5 { vals[4] as u32 } else { 0 };
                return Some((vals[0], vals[1], vals[2], settle, meter));
            }
        }
    }
    None
}

/// Read settle time from diversity-smart.txt (S line), default 20ms
pub fn load_smart_settle_ms() -> u32 {
    let path = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("diversity-smart.txt")));
    let path = match path { Some(p) => p, None => return 20 };
    let content = match std::fs::read_to_string(&path) { Ok(c) => c, Err(_) => return 20 };
    for line in content.lines() {
        let line = line.trim();
        if (line.starts_with('S') || line.starts_with('s')) && !line.starts_with('#') {
            if let Ok(ms) = line[1..].trim().parse::<u32>() {
                return ms.clamp(5, 500);
            }
        }
    }
    20
}
use std::env;
use std::fs::OpenOptions;
use std::io::Write as IoWrite;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicU8, AtomicU64};
use std::sync::{Arc, Mutex as StdMutex};

use anyhow::Result;
use log::{info, warn, Level, Log, Metadata, Record};
use tokio::sync::{watch, Mutex};

use sdr_remote_core::DEFAULT_PORT;

use crate::config::ServerConfig;
use crate::network::NetworkService;
use crate::ptt::PttController;
use crate::session::SessionManager;
use crate::spectrum::{Rx2SpectrumProcessor, SpectrumProcessor};

const MAX_LOG_LINES: usize = 500;

pub type LogBuffer = Arc<StdMutex<VecDeque<(Level, String)>>>;

struct GuiLogger {
    inner: env_logger::Logger,
    buffer: LogBuffer,
    file: Option<StdMutex<std::fs::File>>,
}

impl Log for GuiLogger {
    fn enabled(&self, metadata: &Metadata) -> bool {
        self.inner.enabled(metadata) && sdr_remote_core::dev_mode::record_passes(metadata.target())
    }

    fn log(&self, record: &Record) {
        // The developer lines only in the developer mode (build 294), before
        // the fan-out: stderr, the screen and the file see the same lines.
        if self.inner.matches(record) && sdr_remote_core::dev_mode::record_passes(record.target()) {
            self.inner.log(record);
            let line = format!("{}", record.args());
            let mut buf = self.buffer.lock().unwrap();
            if buf.len() >= MAX_LOG_LINES {
                buf.pop_front();
            }
            buf.push_back((record.level(), line.clone()));

            if let Some(ref file_mutex) = self.file {
                if let Ok(mut f) = file_mutex.lock() {
                    let ts = chrono::Local::now().format("%H:%M:%S%.3f");
                    let _ = writeln!(f, "[{} {:5}] {}", ts, record.level(), line);
                    let _ = f.flush();
                }
            }
        }
    }

    fn flush(&self) {
        self.inner.flush();
    }
}

/// The command-line logger: env_logger behind the developer mode's rule
/// (build 294), the same one `GuiLogger` applies.
struct DevGate(env_logger::Logger);

impl Log for DevGate {
    fn enabled(&self, metadata: &Metadata) -> bool {
        self.0.enabled(metadata) && sdr_remote_core::dev_mode::record_passes(metadata.target())
    }

    fn log(&self, record: &Record) {
        if sdr_remote_core::dev_mode::record_passes(record.target()) {
            self.0.log(record);
        }
    }

    fn flush(&self) {
        self.0.flush();
    }
}

/// The log filter when `RUST_LOG` is not set, for both the command line and the
/// window. `zbus` and `tracing` come with the desktop layer on Linux and log
/// lines of kilobytes at info; their warnings and errors still come through.
const LOG_DEFAULT_FILTER: &str = "info,zbus=warn,tracing=warn";

/// A second settings window on a PC that already has a server open (builds
/// 14-15): said in a box in the language of the settings (elsewhere on the
/// terminal, in English like the log), and code 2 like the
/// command-line refusal, so a starter that reads the code sees a refusal. No
/// logger is set yet and the log file is not opened fresh: the running server's
/// log gets one appended line, nothing more.
fn refuse_second_window() -> ! {
    // The console first: refused before `hide_console` further on, the box
    // would otherwise sit in front of an empty console window.
    #[cfg(windows)]
    hide_console();
    append_to_server_log(&server_log_path(), &format!("\n[NOT STARTED] {}\n", single_instance::REFUSAL));
    rust_i18n::set_locale(&config::load().language);
    #[cfg(windows)]
    unsafe {
        use windows::core::{w, HSTRING, PCWSTR};
        use windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONINFORMATION, MB_OK};
        let msg = HSTRING::from(rust_i18n::t!("srv_already_running").to_string());
        MessageBoxW(None, PCWSTR(msg.as_ptr()), w!("ThetisLink Server"), MB_OK | MB_ICONINFORMATION);
    }
    // No box elsewhere: the terminal the window was started from says it.
    #[cfg(not(windows))]
    eprintln!("Not started: {}", single_instance::REFUSAL);
    std::process::exit(2);
}

/// A start that had to wait for the previous server to let go says so: the
/// pause is seconds at most, and otherwise nothing explains it.
fn log_claim_wait(claim: &single_instance::Claim) {
    let waited = claim.waited();
    if !waited.is_zero() {
        log::info!("Waited {} ms for the previous server on this PC to let go", waited.as_millis());
    }
}

/// What stops the command-line server from outside: Ctrl+C, and on Linux SIGTERM too
/// (`systemctl stop`).
async fn cli_stop_from_outside() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{signal, SignalKind};
        if let Ok(mut term) = signal(SignalKind::terminate()) {
            tokio::select! {
                _ = tokio::signal::ctrl_c() => {}
                _ = term.recv() => {}
            }
            return;
        }
    }
    let _ = tokio::signal::ctrl_c().await;
}

/// Hide the console window in GUI mode (Windows only)
#[cfg(windows)]
fn hide_console() {
    unsafe {
        extern "system" {
            fn FreeConsole() -> i32;
        }
        FreeConsole();
    }
}

fn print_usage() {
    eprintln!("Usage: sdr-remote-server [OPTIONS]");
    eprintln!();
    eprintln!("Options:");
    eprintln!("  --tci <ADDR>           TCI address of Thetis or hpsdr-rs (e.g. 127.0.0.1:40001)");
    eprintln!("  --thetis-path <PATH>   Path to Thetis.exe for auto-launch on POWER ON");
    eprintln!("  --amplitec-port <COM>  COM port for Amplitec 6/2 antenna switch");
    eprintln!("  --spe-port <COM>       COM port for SPE Expert 1.3K-FA amplifier");
    eprintln!("  --rf2k <ADDR>          RF2K-S Pi address (e.g. 192.168.1.3:8080)");
    eprintln!();
    eprintln!("The password (and 2FA) come from the saved settings; without a saved");
    eprintln!("password the server does not start this way.");
    eprintln!();
    eprintln!("Without arguments, a settings GUI is shown.");
    // The trial's options, a development build only (build 257).
    #[cfg(feature = "naspelen")]
    {
        eprintln!();
        eprintln!("{}", trial::USAGE);
    }
}

/// The server's log, next to the executable. The one place that says where:
/// the logger, the panic hook and two diagnostics in `network.rs` all write to
/// it, and the diagnosis report reads it.
pub(crate) fn server_log_path() -> std::path::PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .unwrap_or_else(|| std::path::PathBuf::from("."))
        .join("thetislink-server.log")
}

/// Where the previous run's log is kept: `thetislink-server.previous.log`.
pub(crate) fn previous_log_path(path: &std::path::Path) -> std::path::PathBuf {
    path.with_extension("previous.log")
}

/// Open the log for a new run: the previous run's log moved aside first, then a
/// new one, held in APPEND mode.
///
/// Moved aside, not emptied: a restart is often what made the trouble go away,
/// and emptying the log took the only account of that trouble with it (a tuner
/// that would not tune, 2026-10-30). One run back is kept, no more. A log that
/// cannot be moved (held open elsewhere) is emptied as before, and the second
/// value is then `false`: the caller says so once the logger is up
/// (`previous_log_not_kept`), because the `.previous.log` beside it is then from
/// an earlier run, and nothing in its lines (they carry no date) would tell.
///
/// Append, not write. The panic hook and two diagnostics open the same file
/// separately and add to its end; a handle that writes from its own position
/// went on writing over what they had added. Field test 2026-10-01 11:00:42:
/// the safety task panicked on purpose, the log said "the panic line above
/// says where", and there was no panic line - the logger had written over it.
fn open_log_fresh(path: &std::path::Path) -> std::io::Result<(std::fs::File, bool)> {
    let moved = !path.exists() || std::fs::rename(path, previous_log_path(path)).is_ok();
    OpenOptions::new().create(true).write(true).truncate(true).open(path)?;
    let log = OpenOptions::new().append(true).open(path)?;
    Ok((log, moved))
}

/// What the log says when the previous run could not be moved aside. A
/// `log::warn!`, not a line written into the file, so it is also in the log
/// window and in a report. It names both files: a lock on either one stops the
/// move, and with only the log named a held `.previous.log` sent the reader to
/// the wrong file.
pub(crate) fn previous_log_not_kept(path: &std::path::Path) -> String {
    let name = |p: &std::path::Path| p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let previous = name(&previous_log_path(path));
    format!("{} could not be moved aside to {previous} (one of the two open in another program?); \
        {previous} is from an earlier run.", name(path))
}

/// Every way a server starts meets in `run_server_async`, and that is where it
/// refuses: no password, a weak one, or 2FA on without a full key - before
/// anything opens a port. A way added later is covered without knowing it.
#[cfg(test)]
mod start_gate_tests {
    use super::{run_server_async, ServerConfig};
    use std::time::Duration;

    /// The reason the gate gave, or `None` when the server got past it.
    async fn gate_says(config: ServerConfig) -> Option<String> {
        let (tx, rx) = tokio::sync::watch::channel(false);
        let run = run_server_async(config, rx, None, None, None, None, None, None, None, None, None, None, None, None, None);
        tokio::pin!(run);
        match tokio::time::timeout(Duration::from_millis(1_500), &mut run).await {
            Ok(Err(e)) if e.to_string().starts_with("not started") => Some(e.to_string()),
            // Past the gate: running, or stopped for a reason of its own (a
            // port taken by another program) - not the gate's.
            Ok(_) => None,
            Err(_) => {
                let _ = tx.send(true);
                let _ = tokio::time::timeout(Duration::from_secs(10), &mut run).await;
                None
            }
        }
    }

    /// Both states of the gate (a gate that refused every start
    /// stayed green): each refusal with its own reason, and valid credentials
    /// let through.
    #[tokio::test]
    async fn the_server_does_not_start_without_proper_credentials() {
        let said = |s: Option<String>, want: &str| {
            let s = s.unwrap_or_else(|| panic!("not refused: wanted {want:?}"));
            assert!(s.contains(want), "{s}: wanted {want:?}");
        };
        said(gate_says(ServerConfig::default()).await, "no password");
        said(gate_says(ServerConfig { password: Some("weak".into()), ..ServerConfig::default() }).await, "too weak");
        let two_fa_no_key = ServerConfig {
            password: Some("secret99".into()),
            totp_enabled: true,
            totp_secret: Some(String::new()),
            ..ServerConfig::default()
        };
        said(gate_says(two_fa_no_key).await, "2FA");
        let valid = ServerConfig {
            password: Some("secret99".into()),
            totp_enabled: true,
            totp_secret: Some(sdr_remote_core::auth::generate_totp_secret()),
            ..ServerConfig::default()
        };
        assert_eq!(gate_says(valid).await, None, "valid credentials pass the gate");
    }
}

/// A server signs in at the relay as the station only once it holds its port
/// (build 14). Before that, a server that would never get the port pushed the
/// working one out of the station slot for its whole 30 s retry, and the two
/// then took turns every five seconds ("the ghost of the FT-991A", 2026-08-21).
///
/// A text pin on the order in `run_server_async`: it says where the two calls
/// stand, not that they run. The strings are split so this test's own text is
/// not what it finds.
#[cfg(test)]
mod relay_after_port_tests {
    #[test]
    fn the_relay_sign_in_comes_after_the_port_is_bound() {
        let src = include_str!("main.rs");
        let body = &src[src.find(&["async fn ", "run_server_async("].concat()).expect("run_server_async")..];
        let bind = body.find(&["let network = ", "NetworkService::new("].concat()).expect("the port bind");
        let sign_in = body.find(&["RelayMonitor::", "start_threaded_quic("].concat()).expect("the relay sign-in");
        assert!(sign_in > bind, "the relay sign-in must come after NetworkService::new has the port");
    }

    /// The window's claim comes before its log file is opened fresh (build
    /// 15): a refused second window used to empty the running server's log
    /// down to its own refusal line (a test of build 14).
    #[test]
    fn the_window_claims_before_it_opens_its_log_fresh() {
        let src = include_str!("main.rs");
        let gui = &src[src.find(&["// GUI mode - ", "dual logger"].concat()).expect("the GUI branch")..];
        let claim = gui.find(&["single_instance::", "claim_patiently("].concat()).expect("the claim");
        let fresh = gui.find(&["open_log_", "fresh(&log_path)"].concat()).expect("the fresh log");
        assert!(claim < fresh, "the claim must come before the log file is opened fresh");
    }

    /// A log that could not be moved aside is said through the logger, so the
    /// log window and a report have it too, which only works once the logger
    /// is set.
    #[test]
    fn a_log_not_moved_aside_is_said_after_the_logger_is_set() {
        let src = include_str!("main.rs");
        let gui = &src[src.find(&["// GUI mode - ", "dual logger"].concat()).expect("the GUI branch")..];
        let logger = gui.find(&["log::set_boxed_", "logger(Box::new(GuiLogger"].concat()).expect("the logger");
        let said = gui.find(&["log::warn!(\"{}\", previous_log_", "not_kept(&log_path))"].concat()).expect("the warning");
        assert!(logger < said, "the warning must come after the logger is set");
        // And only when the log was not moved: the other way it is said at every start.
        assert!(gui[..said].trim_end().ends_with("if !log_moved {"), "the warning hangs on the move failing");
    }
}

#[cfg(test)]
mod log_file_tests {
    use super::{open_log_fresh, previous_log_path};
    use std::io::Write;

    /// What another writer adds at the end survives the logger's next line.
    #[test]
    fn a_line_added_by_another_writer_is_not_written_over() {
        let path = std::env::temp_dir().join(format!("tl-log-test-{}.log", std::process::id()));
        std::fs::write(&path, "from an earlier run that must go\n").unwrap();
        let _ = std::fs::remove_file(previous_log_path(&path));
        let (mut logger, _) = open_log_fresh(&path).unwrap();
        logger.write_all(b"one\n").unwrap();
        {
            let mut hook = std::fs::OpenOptions::new().append(true).open(&path).unwrap();
            hook.write_all(b"[PANIC] here\n").unwrap();
        }
        logger.write_all(b"two\n").unwrap();
        drop(logger);
        let text = std::fs::read_to_string(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(previous_log_path(&path));
        assert_eq!(text, "one\n[PANIC] here\ntwo\n");
    }

    /// Each start keeps the run before it, and only that one: the second start
    /// moves the first run's log aside and drops the one before.
    #[test]
    fn each_start_keeps_the_run_before_it() {
        let path = std::env::temp_dir().join(format!("tl-log-prev-{}.log", std::process::id()));
        let previous = previous_log_path(&path);
        assert_eq!(previous.file_name().unwrap(), &*format!("tl-log-prev-{}.previous.log", std::process::id()));
        let _ = std::fs::remove_file(&previous);
        std::fs::write(&path, "run 1\n").unwrap();
        for run in ["run 2\n", "run 3\n"] {
            let (mut logger, _) = open_log_fresh(&path).unwrap();
            logger.write_all(run.as_bytes()).unwrap();
        }
        let now = std::fs::read_to_string(&path).unwrap();
        let before = std::fs::read_to_string(&previous).unwrap();
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(&previous);
        assert_eq!((now.as_str(), before.as_str()), ("run 3\n", "run 2\n"));
    }

    /// A log held open without leave to delete it (as an editor can) cannot be
    /// moved aside. The caller hears so, because the `.previous.log` beside it
    /// is then from an earlier run, and the line it logs names both files.
    #[cfg(windows)]
    #[test]
    fn a_log_that_cannot_be_moved_aside_says_so() {
        use std::os::windows::fs::OpenOptionsExt;
        let path = std::env::temp_dir().join(format!("tl-log-held-{}.log", std::process::id()));
        let previous = previous_log_path(&path);
        let _ = std::fs::remove_file(&previous);
        std::fs::write(&path, "run 1\n").unwrap();
        // FILE_SHARE_READ | FILE_SHARE_WRITE, no FILE_SHARE_DELETE: a rename fails,
        // a truncate does not.
        let holder = std::fs::OpenOptions::new().read(true).share_mode(1 | 2).open(&path).unwrap();
        let (mut logger, moved) = open_log_fresh(&path).unwrap();
        logger.write_all(b"run 2\n").unwrap();
        drop(logger);
        drop(holder);
        let text = std::fs::read_to_string(&path).unwrap();
        let kept = previous.exists();
        let _ = std::fs::remove_file(&path);
        assert_eq!(text, "run 2\n");
        assert!(!moved && !kept, "nothing was moved aside, and the caller knows");
        let said = super::previous_log_not_kept(&path);
        for file in [&path, &previous] {
            let name = file.file_name().unwrap().to_string_lossy().into_owned();
            assert!(said.contains(&name), "{name} is not named: {said}");
        }
    }

    /// The first start on a PC has no log to keep, and starts all the same.
    #[test]
    fn a_first_start_without_a_log_opens_one() {
        let path = std::env::temp_dir().join(format!("tl-log-first-{}.log", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(previous_log_path(&path));
        let (mut logger, _) = open_log_fresh(&path).unwrap();
        logger.write_all(b"first\n").unwrap();
        drop(logger);
        let kept = previous_log_path(&path).exists();
        let text = std::fs::read_to_string(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        assert_eq!((text.as_str(), kept), ("first\n", false));
    }
}

/// Install a panic hook that writes panic info to thetislink-server.log next to
/// the executable, then delegates to the default handler so CLI-mode stderr is
/// unchanged.
///
/// In GUI-mode autostart, stderr goes nowhere - without this hook a panic in a
/// spawned tokio task (e.g. peripheral init racing an unstable USB device on
/// cold-boot) is invisible. Direct file-write avoids depending on `log::` macros,
/// which may be unsafe during panic-unwinding.
fn install_panic_hook() {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let log_path = server_log_path();

        let timestamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let thread = std::thread::current();
        let thread_name = thread.name().unwrap_or("<unnamed>");
        let location = info.location()
            .map(|l| format!("{}:{}", l.file(), l.line()))
            .unwrap_or_else(|| "<unknown>".to_string());
        let payload = info.payload();
        let message = payload.downcast_ref::<&str>().copied()
            .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
            .unwrap_or("<non-string panic payload>");
        let backtrace = std::backtrace::Backtrace::force_capture();

        let entry = format!(
            "\n[PANIC] ts={} thread={} location={} message={}\nbacktrace:\n{}\n",
            timestamp, thread_name, location, message, backtrace
        );

        // Best-effort append. If file-open fails the default handler still runs.
        append_to_server_log(&log_path, &entry);

        default_hook(info);
    }));
}

/// Append `text` to the server's log file, best effort - for what must be
/// readable even when only stderr was set up: a panic, and a command-line start
/// that is refused (a headless start that stopped left nothing to
/// read).
fn append_to_server_log(path: &std::path::Path, text: &str) {
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = f.write_all(text.as_bytes());
    }
}

fn main() -> Result<()> {
    install_panic_hook();

    // Parse command-line arguments
    let args: Vec<String> = env::args().collect();
    // The trial options, only with the feature (build 256): taken out
    // here, so a start with only these still opens the settings screen.
    #[cfg(feature = "naspelen")]
    let args = match trial::take_args(args) {
        Ok(rest) => rest,
        Err(why) => {
            eprintln!("{}", why);
            std::process::exit(2);
        }
    };
    // The replay of the transmit chain, only with the feature (build 246).
    #[cfg(feature = "naspelen")]
    if args.get(1).map(String::as_str) == Some("--naspelen") {
        std::process::exit(tx_replay::run_cli(&args[2..]));
    }
    let mut tci_addr: Option<String> = None;
    let mut thetis_path: Option<String> = None;
    let mut amplitec_port: Option<String> = None;
    let mut spe_port: Option<String> = None;
    let mut rf2k_addr: Option<String> = None;
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--tci" => {
                i += 1;
                tci_addr = Some(args.get(i).cloned().unwrap_or_default());
            }
            "--thetis-path" => {
                i += 1;
                thetis_path = Some(args.get(i).cloned().unwrap_or_default());
            }
            "--amplitec-port" => {
                i += 1;
                amplitec_port = Some(args.get(i).cloned().unwrap_or_default());
            }
            "--spe-port" => {
                i += 1;
                spe_port = Some(args.get(i).cloned().unwrap_or_default());
            }
            "--rf2k" => {
                i += 1;
                rf2k_addr = Some(args.get(i).cloned().unwrap_or_default());
            }
            "--help" | "-h" => {
                print_usage();
                return Ok(());
            }
            other => {
                eprintln!("Unknown argument: {}", other);
                print_usage();
                std::process::exit(2);
            }
        }
        i += 1;
    }

    let has_cli_args = tci_addr.is_some()
        || thetis_path.is_some() || amplitec_port.is_some()
        || spe_port.is_some() || rf2k_addr.is_some();

    if has_cli_args {
        // CLI mode - env_logger, no GUI. The developer mode is never on here
        // (no settings screen), so its lines stay out (build 294).
        let env_log = env_logger::Builder::from_env(env_logger::Env::default().default_filter_or(LOG_DEFAULT_FILTER)).build();
        log::set_max_level(env_log.filter());
        log::set_boxed_logger(Box::new(DevGate(env_log))).unwrap();

        // One server per PC (build 14), before anything opens a port or signs
        // in at the relay. Held until this branch ends, i.e. for the server's life.
        let _instance = match single_instance::claim_patiently(
            &single_instance::name(), single_instance::PATIENCE, single_instance::PATIENCE_STEP)
        {
            Some(claim) => claim,
            None => {
                let why = single_instance::REFUSAL;
                log::error!("Not started: {why}");
                append_to_server_log(&server_log_path(), &format!("\n[NOT STARTED] {why}\n"));
                std::process::exit(2);
            }
        };
        log_claim_wait(&_instance);
        crate::serial_ports::log_ports(&crate::serial_ports::names());

        let defaults = ServerConfig::default();
        // What a command-line start takes from the saved settings: the
        // password and the 2FA key - without a password it does not start, it
        // would admit anyone who reaches its port (build 128) - and the relay,
        // so a server without a screen is reachable without a forwarded port
        // (build 135). The rest runs on defaults and the command line.
        let saved = crate::config::load();
        let (password, totp_secret) = match crate::config::cli_credentials(&saved, crate::config::may_write()) {
            Ok(credentials) => credentials,
            Err(why) => {
                log::error!("Not started: {why}");
                append_to_server_log(&server_log_path(), &format!("\n[NOT STARTED] {why}\n"));
                std::process::exit(2);
            }
        };
        let amp_en = amplitec_port.is_some() || defaults.amplitec_port.is_some();
        let spe_en = spe_port.is_some() || defaults.spe_port.is_some();
        let rf2k_en = rf2k_addr.is_some() || defaults.rf2k_addr.is_some();
        let ub_en = defaults.ultrabeam_port.is_some();
        let rot_en = defaults.rotor_addr.is_some();
        let config = ServerConfig {
            tci_addr: tci_addr.or(defaults.tci_addr),
            spectrum_enabled: true,
            rx2_present: defaults.rx2_present,
            thetis_path: thetis_path.or(defaults.thetis_path),
            yaesu_port: defaults.yaesu_port,
            yaesu_enabled: defaults.yaesu_enabled,
            yaesu_baud: defaults.yaesu_baud,
            yaesu_ssb_switch_on_ptt: defaults.yaesu_ssb_switch_on_ptt,
            yaesu_memory_write_ack: false,
            yaesu_audio_device: defaults.yaesu_audio_device,
            yaesu_audio_output_device: defaults.yaesu_audio_output_device,
            yaesu2_port: defaults.yaesu2_port,
            yaesu2_enabled: defaults.yaesu2_enabled,
            yaesu2_baud: defaults.yaesu2_baud,
            yaesu2_audio_device: defaults.yaesu2_audio_device,
            yaesu2_audio_output_device: defaults.yaesu2_audio_output_device,
            chat_answers_seen: saved.chat_answers_seen,
            yaesu_model_last: defaults.yaesu_model_last,
            yaesu2_model_last: defaults.yaesu2_model_last,
            yaesu_audio_channel: defaults.yaesu_audio_channel,
            yaesu2_audio_channel: defaults.yaesu2_audio_channel,
            yaesu_rx_levels_tuned: defaults.yaesu_rx_levels_tuned,
            yaesu_rx_gain_db: defaults.yaesu_rx_gain_db,
            yaesu2_rx_gain_db: defaults.yaesu2_rx_gain_db,
            yaesu2_ssb_switch_on_ptt: defaults.yaesu2_ssb_switch_on_ptt,
            yaesu2_memory_write_ack: defaults.yaesu2_memory_write_ack,
            amplitec_port: amplitec_port.or(defaults.amplitec_port),
            amplitec_labels: defaults.amplitec_labels,
            amplitec_max_w: defaults.amplitec_max_w,
            amplitec_tx_blocked: defaults.amplitec_tx_blocked,
            amplitec_b_radio: defaults.amplitec_b_radio,
            amplitec_tune_watts: defaults.amplitec_tune_watts,
            show_amplitec_window: false, // no GUI in CLI mode
            show_tuner_window: false, // no GUI in CLI mode
            spe_port: spe_port.or(defaults.spe_port),
            show_spe_window: false, // no GUI in CLI mode
            rf2k_addr: rf2k_addr.or(defaults.rf2k_addr),
            show_rf2k_window: false, // no GUI in CLI mode
            show_chat_window: false, // no GUI in CLI mode
            chat_window_pos: None,
            chat_window_size: None,
            ultrabeam_port: defaults.ultrabeam_port,
            port_ids: Vec::new(), // the ports come from the command line
            show_ultrabeam_window: false, // no GUI in CLI mode
            rotor_addr: defaults.rotor_addr,
            show_rotor_window: false, // no GUI in CLI mode
            rotor_backend: defaults.rotor_backend,
            pstrotator_host: defaults.pstrotator_host,
            pstrotator_port: defaults.pstrotator_port,
            pstrotator_feedback_port: defaults.pstrotator_feedback_port,
            pstrotator_has_elevation: defaults.pstrotator_has_elevation,
            pstrotator_listen_enabled: defaults.pstrotator_listen_enabled,
            pstrotator_listen_port: defaults.pstrotator_listen_port,
            tuner_window_pos: None,
            amplitec_window_pos: None,
            spe_window_pos: None,
            rf2k_window_pos: None,
            ultrabeam_window_pos: None,
            rotor_window_pos: None,
            amplitec_enabled: amp_en,
            spe_enabled: spe_en,
            rf2k_enabled: rf2k_en,
            ultrabeam_enabled: ub_en,
            rotor_enabled: rot_en,
            main_window_pos: None,
            layout_grids: String::new(),
            layout_memories: Vec::new(),
            ui_zoom: 1.0,
            main_window_size: None,
            tuner_window_size: None,
            amplitec_window_size: None,
            spe_window_size: None,
            rf2k_window_size: None,
            ultrabeam_window_size: None,
            rotor_window_size: None,
            theme: defaults.theme,
            theme_custom: defaults.theme_custom,
            language: defaults.language,
            autostart: false,
            // CLI mode: never (build 294).
            developer_mode: false,
            tx_measurement: false,
            active_pa: 0,
            // CLI mode: the stored PA settings are not read, so the PA policy runs
            // on its own defaults - one PA in Operate, drive back to 100 % when none is.
            pa_default_drive: crate::pa_policy::DEFAULT_PA_DRIVE,
            pa_single_operate: true,
            rf2k_last_seen_operate: None,
            rf2k_saved_drive: None,
            spe_saved_drive: None,
            ultrabeam_show_menu: defaults.ultrabeam_show_menu,
            mcp2221_section_expanded: defaults.mcp2221_section_expanded,
            dxcluster_server: defaults.dxcluster_server,
            dxcluster_callsign: defaults.dxcluster_callsign,
            dxcluster_enabled: defaults.dxcluster_enabled,
            dxcluster_expiry_min: defaults.dxcluster_expiry_min,
            totp_enabled: totp_secret.is_some(),
            password: Some(password),
            totp_secret,
            friendly_name: defaults.friendly_name,
            relay_enabled: saved.relay_enabled,
            relay_url: saved.relay_url.clone(),
            relay_station: saved.relay_station.clone(),
            relay_token: saved.relay_token.clone(),
            allow_direct: saved.allow_direct,
            tuners: defaults.tuners,
            rotors: defaults.rotors,
        };
        info!("Starting with tci={:?}", config.tci_addr);
        let rt = tokio::runtime::Runtime::new()?;
        rt.block_on(async {
            let (shutdown_tx, shutdown_rx) = watch::channel(false);

            // Create SPE Expert if configured (CLI mode)
            let spe_arc = if let Some(ref port) = config.spe_port {
                info!("SPE Expert starting on {} (connects in the background)", port);
                Some(Arc::new(spe_expert::SpeExpert::new(port)))
            } else {
                None
            };

            // CLI mode: tuners are built inside `run_server_async` from
            // `config.tuners` (post-MCP2221A refactor); no prebuild here.
            let server = run_server_async(config, shutdown_rx, None, None, spe_arc, None, None, None, None, None, None, None, None, None, None);
            tokio::pin!(server);
            let result = tokio::select! {
                result = &mut server => result,
                _ = cli_stop_from_outside() => {
                    info!("Shutting down...");
                    let _ = shutdown_tx.send(true);
                    // Let the server finish rather than dropping it here: its
                    // end is where the PTT is released and the radios are put
                    // back (run_server_async, after its select).
                    server.await
                }
            };
            if let Err(e) = result {
                log::error!("Server error: {}", e);
            }
        });
    } else {
        // GUI mode - dual logger (stderr + buffer) and hide console
        let log_buffer: LogBuffer = Arc::new(StdMutex::new(VecDeque::new()));

        let env_log = env_logger::Builder::from_env(
            env_logger::Env::default().default_filter_or(LOG_DEFAULT_FILTER),
        )
        .build();
        let max_level = env_log.filter();

        // One server per PC (build 14), claimed before the log file is opened
        // fresh: a refused second start wiped the running server's log down to
        // its own refusal (a test of build 14). Held until this branch
        // ends, i.e. until the window closes.
        let _instance = match single_instance::claim_patiently(
            &single_instance::name(), single_instance::PATIENCE, single_instance::PATIENCE_STEP)
        {
            Some(claim) => claim,
            None => refuse_second_window(),
        };

        // Open log file next to the executable
        let log_path = server_log_path();
        let (log_file, log_moved) = match open_log_fresh(&log_path) {
            Ok((f, moved)) => {
                eprintln!("Log file: {}", log_path.display());
                (Some(StdMutex::new(f)), moved)
            }
            Err(e) => {
                eprintln!("Warning: could not open log file {}: {}", log_path.display(), e);
                (None, true)
            }
        };

        log::set_boxed_logger(Box::new(GuiLogger {
            inner: env_log,
            buffer: log_buffer.clone(),
            file: log_file,
        }))
        .unwrap();
        log::set_max_level(max_level);
        // Said now that there is a log: the claim and the move came before the logger.
        if !log_moved {
            log::warn!("{}", previous_log_not_kept(&log_path));
        }
        if let Some(why) = _instance.unavailable() {
            log::warn!("single-instance check unavailable ({why}); started without it");
        }
        log_claim_wait(&_instance);

        #[cfg(windows)]
        hide_console();

        let config = config::load();
        // The developer mode as saved (build 294), before anything is logged
        // that it holds back.
        sdr_remote_core::dev_mode::set(config.developer_mode);
        // Apply the saved UI language before the GUI starts up.
        rust_i18n::set_locale(&config.language);

        let icon = egui::IconData {
            rgba: include_bytes!(concat!(env!("OUT_DIR"), "/icon_rgba.bin")).to_vec(),
            width: 32,
            height: 32,
        };
        let main_sz = config.main_window_size.unwrap_or([500.0, 400.0]);
        let mut viewport = egui::ViewportBuilder::default()
            .with_inner_size(main_sz)
            .with_title(format!("ThetisLink Server v{}", sdr_remote_core::version_string()))
            .with_icon(std::sync::Arc::new(icon));
        if let Some(pos) = config.main_window_pos {
            viewport = viewport.with_position(egui::pos2(pos[0], pos[1]));
        }
        let native_options = eframe::NativeOptions {
            viewport,
            ..Default::default()
        };

        // A stop from outside (SIGTERM, SIGINT, SIGHUP) closes the window, for the rest of the
        // process (`exit_signal`).
        exit_signal::listen();
        let _ = eframe::run_native(
            &format!("ThetisLink Server v{}", sdr_remote_core::version_string()),
            native_options,
            Box::new(move |cc| {
                let ctx = cc.egui_ctx.clone();
                exit_signal::STOP.on_ask(move || ctx.request_repaint());
                Ok(Box::new(ui::ServerApp::new(config, log_buffer)))
            }),
        );
    }

    Ok(())
}

pub async fn run_server_async(
    config: ServerConfig,
    shutdown_rx: watch::Receiver<bool>,
    amplitec_prebuilt: Option<Arc<amplitec::AmplitecSwitch>>,
    tuners_prebuilt: Option<Arc<tuner::Tuners>>,
    spe_prebuilt: Option<Arc<spe_expert::SpeExpert>>,
    rf2k_prebuilt: Option<Arc<rf2k::Rf2k>>,
    ultrabeam_prebuilt: Option<Arc<ultrabeam::UltraBeam>>,
    rotor_prebuilt: Option<Arc<rotor::Rotor>>,
    cat_cmd_rx: Option<tokio::sync::mpsc::Receiver<String>>,
    drive_level_shared: Option<Arc<AtomicU8>>,
    active_pa_shared: Option<Arc<AtomicU8>>,
    vfo_freq_shared: Option<Arc<AtomicU64>>,
    vfo_b_freq_shared: Option<Arc<AtomicU64>>,
    yaesu_prebuilt: Option<Arc<yaesu::YaesuRadio>>,
    // Shared lock-free state for the Status panel. CLI mode
    // passes `None`; GUI mode passes pre-allocated probes.
    status_panel_state: Option<crate::audio_stats::StatusPanelShared>,
) -> Result<()> {
    let bind_addr: SocketAddr = format!("0.0.0.0:{}", DEFAULT_PORT).parse()?;
    info!("ThetisLink Server v{} starting up...", sdr_remote_core::version_string());
    // Which build is this? During a release the version string carries no build
    // number (BUILD = None), so two exes an hour apart look identical in the log -
    // and a measurement run against the wrong one costs a full round trip. The
    // executable's own timestamp settles it without adding a build number back.
    if let Ok(t) = std::env::current_exe()
        .and_then(std::fs::metadata)
        .and_then(|m| m.modified())
    {
        let secs = t.duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        info!("Executable built/copied at epoch {} ({})", secs,
              std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_default());
    }
    info!("PA3GHM: Remote control for Thetis SDR + Yaesu FT-991A / FTX-1 (dual-radio)");
    info!("Licensed under GPL-2.0-or-later: source: https://github.com/cjenschede/ThetisLink");

    // The one place every start meets, before anything opens a port: no server
    // without a password of the button's strength, nor with 2FA on and no full
    // key - whichever way it was started, and whatever way is added later.
    let (password, totp_secret) =
        crate::config::start_credentials(config.password.as_deref(), config.totp_enabled, config.totp_secret.as_deref())
            .map_err(|why| {
                log::error!("Not started: {why}");
                anyhow::anyhow!("not started: {why}")
            })?;

    // Derive Status-panel state from the optional incoming bundle
    // (GUI mode) or construct a one-shot bundle for CLI mode so the rest of
    // run_server_async can always operate on real Arc<>s.
    let status_panel_state = status_panel_state
        .unwrap_or_else(audio_stats::StatusPanelShared::new);
    let audio_stats = status_panel_state.audio.clone();
    // Each radio's receive gain from the settings (build 18).
    status_panel_state.rx_gains.load(&config);
    let tci_probe = status_panel_state.tci.clone();
    let server_start = status_panel_state.server_start;

    // Session manager, with what the gate at the top let through.
    let session = Arc::new(Mutex::new(SessionManager::new(Some(password), totp_secret)));
    // Publish to the Status-panel slot so the UI can read it.
    // CLI mode also publishes - harmless even though no UI reads from it.
    let _ = status_panel_state.session_slot.set(session.clone());

    // PTT controller. `tci_addr=None` is a valid Yaesu-only setup; do not
    // silently probe localhost because that makes Thetis look required.
    let tci_addr_configured = config.tci_addr.as_deref().map(|s| !s.trim().is_empty()).unwrap_or(false);
    if let Some(ref tci_addr_str) = config.tci_addr {
        if tci_addr_configured {
            info!("TCI mode: connecting to ws://{}", tci_addr_str);
        }
    }
    if !tci_addr_configured {
        info!("TCI mode: disabled (no Thetis TCI address configured)");
    }
    let ptt = Arc::new(Mutex::new(PttController::new_tci(
        config.tci_addr.as_deref().filter(|s| !s.trim().is_empty()),
        config.thetis_path.clone(),
    )));
    // The Amplitec window shows the RX-only warning from the same flag the
    // heartbeat sends (build 217).
    let _ = status_panel_state
        .rx_only_unguarded_slot
        .set(ptt.lock().await.rx_only_unguarded_handle());

    // Spectrum processor
    let spectrum = Arc::new(Mutex::new(SpectrumProcessor::new()));

    // RX2 spectrum processor
    let rx2_spectrum = Arc::new(Mutex::new(Rx2SpectrumProcessor::new()));

    // TCI IQ stream -> spectrum processor
    if config.spectrum_enabled && tci_addr_configured {
        let tci_iq_rate = 384_000u32; // Initial default, updated dynamically from TCI IQ frame header
        {
            let mut s = spectrum.lock().await;
            s.init_ddc_fft(tci_iq_rate);
            s.set_tci_mode(true);
        }
        {
            let mut s = rx2_spectrum.lock().await;
            s.init_ddc_fft(tci_iq_rate);
            s.set_tci_mode(true);
        }
        info!("TCI mode: spectrum from TCI IQ stream ({}kHz)", tci_iq_rate / 1000);
    }

    // Amplitec antenna switch - use prebuilt (from GUI) or create here (CLI mode)
    // The serial thread retries internally, so we always create the
    // instance as soon as the port is configured - even if the
    // device is currently offline. The UI sees `connected=false` until the
    // board is connected again.
    let amplitec = if amplitec_prebuilt.is_some() {
        amplitec_prebuilt
    } else if config.amplitec_enabled && config.amplitec_port.is_some() {
        let port_name = config.amplitec_port.as_ref().unwrap();
        info!("Amplitec 6/2 starting on {} (thread retries until reachable)", port_name);
        Some(Arc::new(amplitec::AmplitecSwitch::new(port_name)))
    } else {
        None
    };

    // SPE Expert amplifier - use prebuilt (from GUI) or create here (CLI mode)
    // Must be created BEFORE tuner so tuner can reference it for safe tune
    let spe = if spe_prebuilt.is_some() {
        spe_prebuilt
    } else if config.spe_enabled && config.spe_port.is_some() {
        let port_name = config.spe_port.as_ref().unwrap();
        info!("SPE Expert starting on {} (connects in the background)", port_name);
        Some(Arc::new(spe_expert::SpeExpert::new(port_name)))
    } else {
        None
    };

    // Shared CAT channel for tuner + RF2K-S tune carrier (CLI mode only, GUI passes prebuilt)
    // In GUI mode, cat_cmd_rx already carries CAT commands from ui.rs's shared channel.
    // In CLI mode, we create one here if tuner or RF2K needs it.
    let any_tuner_enabled = config.tuners.iter().any(|t| t.enabled);
    let needs_cat = tuners_prebuilt.is_none() && (any_tuner_enabled || (config.rf2k_enabled && config.rf2k_addr.is_some()));
    let (cli_cat_tx, cli_cat_rx) = if needs_cat && cat_cmd_rx.is_none() {
        let (tx, rx) = tokio::sync::mpsc::channel(16);
        (Some(tx), Some(rx))
    } else {
        (None, None)
    };
    // Merge: use existing cat_cmd_rx (from GUI) or new CLI channel
    let shared_cat_rx = cat_cmd_rx.or(cli_cat_rx);

    // RF2K-S power amplifier (HTTP) - use prebuilt (from GUI) or create here (CLI mode)
    // Must be created BEFORE tuner so tuner can reference it for safe tune
    let rf2k = if rf2k_prebuilt.is_some() {
        rf2k_prebuilt
    } else if config.rf2k_enabled && config.rf2k_addr.is_some() {
        let addr = config.rf2k_addr.as_ref().unwrap();
        info!("RF2K-S connecting to {}", addr);
        Some(Arc::new(rf2k::Rf2k::new(addr, cli_cat_tx.clone(), drive_level_shared.clone())))
    } else {
        None
    };

    // StockCorner tuners - use prebuilt (from GUI) or create here (CLI mode).
    // Multi-instance: 0 to MAX_TUNERS tuners, each on its own MCP2221A board.
    let spe_arc = spe.as_ref().map(|s| s.clone());
    let rf2k_arc = rf2k.as_ref().map(|r| r.clone());
    let (tuners, tuner_cat_rx) = if let Some(t) = tuners_prebuilt {
        (t, shared_cat_rx)
    } else if any_tuner_enabled {
        // Need a tx half for the tuner thread(s) to push ZZTU1/ZZTU0. Prefer
        // the CLI-side tx (so the rx half is `shared_cat_rx`); otherwise
        // create a throw-away channel and let the GUI-supplied rx survive.
        let (cat_tx_for_tuner, cat_rx_for_tuner) = if let Some(tx) = cli_cat_tx {
            (tx, shared_cat_rx)
        } else if shared_cat_rx.is_some() {
            // GUI-supplied rx: we don't have a sibling tx, so spawn a fresh
            // (orphan) one. The tuner's writes go to /dev/null, which is OK
            // because the GUI path also routes its own ZZTU1 via the
            // pre-existing cat channel.
            let (tx, _) = tokio::sync::mpsc::channel::<String>(16);
            (tx, shared_cat_rx)
        } else {
            let (tx, rx) = tokio::sync::mpsc::channel(16);
            (tx, Some(rx))
        };
        let collection = tuner::Tuners::new(&config.tuners, cat_tx_for_tuner, spe_arc.clone(), rf2k_arc.clone());
        (Arc::new(collection), cat_rx_for_tuner)
    } else {
        // No tuner enabled: build an empty collection so downstream code can
        // still call .primary() (returns None) without conditionals.
        let (throwaway_tx, _) = tokio::sync::mpsc::channel(16);
        let collection = tuner::Tuners::new(&config.tuners, throwaway_tx, spe_arc.clone(), rf2k_arc.clone());
        (Arc::new(collection), shared_cat_rx)
    };
    // Backwards-compat: legacy paths (macros, settings UI, single-tuner status
    // panel) consume `Option<Arc<TunerInstance>>` - give them the primary
    // (first enabled) tuner, matching the pre-multi-tuner behaviour.
    let tuner = tuners.primary();
    // Publish the collection to the Status-panel slot so the UI can render
    // per-tuner debug rows (auto-baseline, override, ratio). `.set` is
    // idempotent-safe via OnceLock.
    let _ = status_panel_state.tuners_slot.set(tuners.clone());

    // RotorInstance is created in
    // the rotor-backend match arm below (only for
    // backend == "mcp2221_yaesu"), so that the Rotor facade and the
    // status_panel RotorInstance share one MCP2221A driver.
    // The three rotor backends (EA7HG TCP / PstRotator UDP / Adafruit
    // MCP2221A) are mutually exclusive - only one active at a time to
    // avoid hardware conflicts.

    // UltraBeam RCU-06 - use prebuilt (from GUI) or create here (CLI mode)
    let ultrabeam = if ultrabeam_prebuilt.is_some() {
        ultrabeam_prebuilt
    } else if config.ultrabeam_enabled && config.ultrabeam_port.is_some() {
        let port_name = config.ultrabeam_port.as_ref().unwrap();
        info!("UltraBeam RCU-06 starting on {} (connects in the background)", port_name);
        Some(Arc::new(ultrabeam::UltraBeam::new(port_name)))
    } else {
        None
    };

    // Rotor - use prebuilt (from GUI) or create here (CLI mode).
    // Backend choice: EA7HG Visual Rotor (default) or PstRotator XML/UDP.
    let rotor_inst = if rotor_prebuilt.is_some() {
        rotor_prebuilt
    } else if config.rotor_enabled {
        match config.rotor_backend.as_str() {
            "pstrotator" => {
                if config.pstrotator_host.is_empty() {
                    log::warn!(
                        "PstRotator backend selected but host is empty; rotor disabled"
                    );
                    None
                } else {
                    info!(
                        "Rotor (PstRotator) -> {}:{} (feedback :{}, ele={})",
                        config.pstrotator_host,
                        config.pstrotator_port,
                        config.pstrotator_feedback_port,
                        config.pstrotator_has_elevation,
                    );
                    let (tx, status) = pstrotator::spawn(pstrotator::PstRotatorConfig {
                        host: config.pstrotator_host.clone(),
                        port: config.pstrotator_port,
                        feedback_port: config.pstrotator_feedback_port,
                        has_elevation: config.pstrotator_has_elevation,
                    });
                    Some(Arc::new(rotor::Rotor::from_handles(tx, status)))
                }
            }
            "mcp2221_yaesu" => {
                // Driven directly via an Adafruit MCP2221A board.
                // Slot 0 in config.rotors;
                // the RotorInstance creates its own poll thread + Rotor
                // facade. We also publish the RotorInstance in
                // `rotor_slot` so the status panel keeps showing its live ADC +
                // Park buttons + DAC slider, and the Rotor
                // facade goes toward the existing client rotor window.
                if let Some(rot_cfg) = config.rotors.first() {
                    if rot_cfg.enabled && rot_cfg.mcp_serial.starts_with("rot_") {
                        let label = if rot_cfg.name.is_empty() {
                            rot_cfg.mcp_serial.clone()
                        } else {
                            rot_cfg.name.clone()
                        };
                        let calibration = mcp2221_yaesu_rotor::RotorCalibration {
                            v_at_0deg: rot_cfg.v_at_0deg,
                            v_at_max_deg: rot_cfg.v_at_max_deg,
                            max_deg: rot_cfg.max_deg,
                            ramp_pct_per_sec: rot_cfg.ramp_pct_per_sec,
                            shortest_route_in_overlap: rot_cfg.shortest_route_in_overlap,
                        };
                        let inst = mcp2221_yaesu_rotor::RotorInstance::new(
                            0,
                            &rot_cfg.mcp_serial,
                            &label,
                            calibration,
                        );
                        let facade = inst.make_rotor_facade();
                        let _ = status_panel_state.rotor_slot.set(inst);
                        info!(
                            "Rotor (Adafruit MCP2221A) instance bound: serial \"{}\" (label \"{}\", cal {:.3}V->{:.3}V @ {}°)",
                            rot_cfg.mcp_serial, label,
                            rot_cfg.v_at_0deg, rot_cfg.v_at_max_deg, rot_cfg.max_deg
                        );
                        Some(Arc::new(facade))
                    } else {
                        log::warn!(
                            "mcp2221_yaesu backend selected but config.rotors[0] is empty or disabled"
                        );
                        None
                    }
                } else {
                    log::warn!(
                        "mcp2221_yaesu backend selected but no rotor in config.rotors: use the wizard to claim a rot_<name> board"
                    );
                    None
                }
            }
            _ => {
                if let Some(addr) = config.rotor_addr.as_ref() {
                    info!("Rotor (EA7HG) connecting to {}", addr);
                    Some(Arc::new(rotor::Rotor::new(addr)))
                } else {
                    None
                }
            }
        }
    } else {
        None
    };

    // PstRotator UDP listener (v2.1.1+): listens in parallel to the
    // active `rotor_backend` for incoming azimuth broadcasts. Only spawn
    // if there is an active Rotor facade to send the command to -
    // without a rotor there is no point.
    let pstrotator_listen_shutdown = if config.pstrotator_listen_enabled {
        if let Some(rotor_arc) = rotor_inst.as_ref() {
            if config.rotor_backend == "pstrotator" {
                warn!(
                    "PstRotator listener: rotor_backend is also 'pstrotator' - \
                     possible feedback loop with outgoing replies. Listener \
                     stays active but watch out for duplicates."
                );
            }
            match pstrotator_listen::spawn(
                pstrotator_listen::ListenConfig { port: config.pstrotator_listen_port },
                rotor_arc.as_ref().clone(),
            ) {
                Ok(shutdown) => Some(shutdown),
                Err(e) => {
                    warn!(
                        "PstRotator listener bind on UDP {} failed: {} (listener disabled for this run)",
                        config.pstrotator_listen_port, e
                    );
                    None
                }
            }
        } else {
            warn!(
                "PstRotator listener enabled but no active rotor backend - \
                 an enabled listener without a target does nothing, listener skipped"
            );
            None
        }
    } else {
        None
    };

    // DX Cluster - needs a login callsign (no hardcoded default; set it in
    // server settings). Skip the connection while it's blank so we never log in
    // with an empty/placeholder call.
    let dxcluster = if config.dxcluster_enabled && !config.dxcluster_callsign.trim().is_empty() {
        info!("DX Cluster: starting (server={}, callsign={}, expiry={}min)", config.dxcluster_server, config.dxcluster_callsign, config.dxcluster_expiry_min);
        Some(Arc::new(dxcluster::DxCluster::new(&config.dxcluster_server, &config.dxcluster_callsign, config.dxcluster_expiry_min)))
    } else {
        if config.dxcluster_enabled {
            info!("DX Cluster: enabled but no callsign configured; not connecting (set your callsign in server settings)");
        }
        None
    };

    // The relay, when it is on: the monitor signs in and hands each session's
    // grant to the QUIC endpoint, which carries the data itself through the
    // relay (since build 133 the only form).
    //
    // Here only the route is made; the sign-in waits until the port is ours
    // (build 14), below `NetworkService::new`.
    let (relay_start, quic_relay) = if config.relay_enabled {
        let relay_cfg = sdr_remote_relay::RelayConfig {
            enabled: config.relay_enabled,
            url: config.relay_url.clone(),
            station: config.relay_station.clone(),
            token: config.relay_token.clone(),
            role: sdr_remote_relay::RelayRole::Station,
            // Station uses replace-on-reconnect already (single station slot); no
            // per-install id needed. Station identity is the station name; no device label.
            instance: String::new(),
            name: String::new(),
            // QUIC through the relay always needs the relay's UDP port.
            udp_port: sdr_remote_relay::relay_udp_port_resolve(true),
            // Set by `start_threaded_quic`.
            quic: false,
        };
        let (grant_tx, grant_rx) = tokio::sync::watch::channel(None);
        // The TCP line: clients on a network that lets no UDP through reach the
        // station over it (build 144).
        let (tcp, tcp_monitor) = sdr_remote_relay::tcp_line();
        (Some((relay_cfg, grant_tx, tcp_monitor)), Some(sdr_remote_quic::RelayRoute::new(grant_rx, Some(tcp))))
    } else {
        (None, None)
    };
    // Network service
    // Discard the `tuner` binding (kept for compat with macros / settings) -
    // NetworkService now takes the full Tuners collection so it can route
    // Tune commands per Amplitec-A position.
    let _ = tuner;

    // Dual-radio slot 1. The 2nd radio
    // is created here from config (works in both GUI and headless mode). Model is
    // per-port autodetected via `ID;` (detect_model) -> every combination 2×991A /
    // 2×FTX1 / mix works; if detect fails (radio off) -> 991A assumption, and the
    // serial thread adopts the radio's real dialect the moment it answers `ID;`
    // (bring-up probe). Slot 0 stays completely untouched.
    yaesu::log_input_devices();
    let yaesu2_prebuilt: Option<Arc<yaesu::YaesuRadio>> = if config.yaesu2_enabled {
        if let Some(ref port) = config.yaesu2_port {
            let baud = config.yaesu2_baud;
            // 991A and not FTX-1, matching slot 0 and matching what
            // `from_id_code` documents: an unknown radio degrades to the shared
            // 991A-compatible dialect. Assuming an FTX-1 here meant a radio that
            // never answered was driven with a parser that a 991A cannot follow
            // - no memory channels, no menu values, and an IF frame read as
            // gibberish.
            // Detected or assumed, said out loud. This line used to print
            // `model=Ft991a` for both, so a port that never answered looked
            // exactly like a radio that had named itself - which is how a
            // detection that could not work stayed hidden.
            let (model, det_baud, how) = match yaesu::detect_model(port, baud) {
                Some((m, b)) => (m, b, "detected"),
                None => (yaesu::RadioModel::Ft991a, baud, "ASSUMED: the port stayed silent"),
            };
            info!("[radio1] slot 1 enabled: {} @ {} baud, model={:?} ({})", port, det_baud, model, how);
            let audio = config.yaesu2_audio_device.clone();
            let audio_out = config.yaesu2_audio_output_device.clone();
            if let Some(what) = yaesu::audio_device_warning(
                1,
                model,
                config.yaesu2_model_last.map(yaesu::RadioModel::from_code),
                audio.as_deref(),
            ) {
                warn!("{}", what);
            }
            match yaesu::YaesuRadio::new_with_model(port, det_baud, audio.as_deref(), audio_out.as_deref(), model, 1, config.yaesu2_audio_channel, config.yaesu2_ssb_switch_on_ptt, config.yaesu2_memory_write_ack) {
                Ok(r) => Some(Arc::new(r)),
                Err(e) => { warn!("[radio1] init failed: {}; slot 1 off, server keeps running", e); None }
            }
        } else {
            warn!("[radio1] enabled but no yaesu2_port configured: slot 1 off");
            None
        }
    } else {
        None
    };

    // What the status panel shows for Thetis and the radios (build 269).
    let configured = audio_stats::Configured {
        thetis: config.thetis_configured(),
        radios: [yaesu_prebuilt.is_some(), yaesu2_prebuilt.is_some()],
    };
    info!("{}", configured.line());
    // In which mode this log is
    // written. The mode is set where it is switched; this says it at each start,
    // from the switch the logger reads and not from the settings.
    info!("{}", sdr_remote_core::dev_mode::state_line(sdr_remote_core::dev_mode::is_on()));
    let _ = status_panel_state.configured.set(configured);
    let _ = status_panel_state.radios.set([yaesu_prebuilt.clone(), yaesu2_prebuilt.clone()]);

    let network = NetworkService::new(
        bind_addr,
        session.clone(),
        ptt.clone(),
        spectrum.clone(),
        rx2_spectrum.clone(),
        shutdown_rx.clone(),
        amplitec,
        tuners,
        spe,
        rf2k,
        ultrabeam,
        rotor_inst,
        config.clone(),
        tuner_cat_rx,
        drive_level_shared,
        active_pa_shared,
        dxcluster,
        vfo_freq_shared,
        vfo_b_freq_shared,
        yaesu_prebuilt.clone(),
        yaesu2_prebuilt.clone(),
        audio_stats.clone(),
        tci_probe.clone(),
        server_start,
        status_panel_state.bind_status.clone(),
        status_panel_state.rx_gains.clone(),
        quic_relay,
    )
    .await?;

    // The port is ours: now sign in at the relay as the station (build 14). A
    // server that cannot get the port has returned above, so it never takes the
    // station slot from one that has it. Own thread (see build 123): keeps the
    // relay ping/echo off the busy DSP runtime, so its scheduling doesn't
    // inflate the measured RTT/jitter.
    let relay_monitor = relay_start.map(|(relay_cfg, grant_tx, tcp_monitor)| {
        let monitor = sdr_remote_relay::RelayMonitor::start_threaded_quic(relay_cfg, grant_tx, Some(tcp_monitor));
        let _ = status_panel_state.relay_status.set(monitor.status_handle());
        info!("Relay: QUIC via the relay, signed in after the port was bound");
        monitor
    });

    info!("Server ready, waiting for connections...");
    let cw_lines_at_exit = network.cw_lines();
    let _ = status_panel_state.tune_key.set(network.tune_key_handle());

    // Advertise on the local network so clients can find us
    // without typing an IP. mDNS failure is non-fatal - manual entry
    // remains the always-on fallback in the clients.
    let mdns_advertiser = match mdns::MdnsAdvertiser::start(
        sdr_remote_core::DEFAULT_PORT,
        config.friendly_name.as_deref(),
    ) {
        Ok(adv) => Some(adv),
        Err(e) => {
            log::warn!("mDNS advertise failed (non-fatal): {}", e);
            None
        }
    };

    // Run until shutdown signal
    let mut shutdown = shutdown_rx;
    tokio::select! {
        result = network.run() => {
            if let Err(e) = result {
                log::error!("Network error: {}", e);
            }
        }
        _ = async { while !*shutdown.borrow_and_update() { shutdown.changed().await.ok(); } } => {
            info!("Shutdown signal received.");
        }
    }

    // Ensure PTT is released on shutdown
    ptt.lock().await.release().await;
    // And every Yaesu key line, before the radios are put back (build 128).
    // The proof is for the loss path; at exit the put-back below is what follows.
    let _down = crate::network::lower_all_key_lines(&cw_lines_at_exit);

    // Put back what this session changed on each Yaesu, and wait for the
    // radio's thread to say it has. The ways out that pass here: closing the
    // window, a restart, Settings; with the window, on Linux, a SIGTERM, SIGINT
    // or SIGHUP (`exit_signal`, which closes the window); in the command line
    // Ctrl+C, and on Linux SIGTERM (`cli_stop_from_outside`). Not: a panic in
    // the server's thread, the end of a Windows session, SIGHUP in the command
    // line, and the last resort of `exit_signal::EXIT_AT_THE_LATEST` (which is
    // why it waits that long). See YaesuRadio::ask_restore_before_exit for why
    // this is not left to a drop.
    let radios: Vec<Arc<yaesu::YaesuRadio>> = [yaesu_prebuilt, yaesu2_prebuilt].into_iter().flatten().collect();
    if !radios.is_empty() {
        let _ = tokio::task::spawn_blocking(move || {
            let refs: Vec<&dyn yaesu::ExitRadio> = radios.iter().map(|r| r.as_ref() as &dyn yaesu::ExitRadio).collect();
            // The same wait as prepare_cw_keying (MENU_BATCH_WAIT), for the same reason:
            // close the server during the FTX-1 menu scan and this wait ran out
            // first, so PC KEYING stayed on RTS and the 991A routing stayed
            // applied - the radio NOT put back, with a line blaming a radio
            // that was off. Nobody had held this one to
            // the 2.6 s that its twin was measured against.
            yaesu::put_back_before_exit(&refs, yaesu::PUT_BACK_WAIT);
        })
        .await;
    }

    // PstRotator listener (v2.1.1+): stop the UDP/TCP listener threads and wait until
    // they have let go of port 12001 (within READ_TIMEOUT, ~500 ms). This thread ends
    // only after it, and the start button waits for this thread: a server started
    // right after finds the port free, where a failed bind is not tried again.
    if let Some(l) = pstrotator_listen_shutdown {
        let gone = tokio::task::spawn_blocking(move || l.stop_and_wait(pstrotator_listen::DROP_WAIT)).await.unwrap_or(false);
        if !gone {
            warn!("PstRotator listener: its threads did not stop within {} ms", pstrotator_listen::DROP_WAIT.as_millis());
        }
    }

    if let Some(monitor) = relay_monitor.as_ref() {
        monitor.stop();
    }
    // Deregister the mDNS service so clients see the server
    // disappear instead of relying on TTL expiry.
    if let Some(adv) = mdns_advertiser {
        adv.shutdown();
    }

    Ok(())
}
