// SPDX-License-Identifier: GPL-2.0-or-later
//! What every radio function does today, recorded: for each function, at rest and with every
//! device connected, the commands it sends and the fields it changes on a press and a release,
//! at three positions and on steps both ways. The record is kept next to this file; a change in
//! what a function does shows as a difference against it. Run with `THETISLINK_RECORD=1` to
//! write the record anew after a change that is meant.

use super::SdrRemoteApp;
use sdr_remote_surface::RadioFunction;
use tokio::sync::mpsc::UnboundedReceiver;

const RECORD: &str = include_str!("radio_function_record.txt");

/// A field as the record shows it: its value, a moment as whether it is set.
trait Shown {
    fn shown(&self) -> String;
}

macro_rules! shown_as_debug {
    ($($t:ty),*) => {
        $(impl Shown for $t {
            fn shown(&self) -> String {
                format!("{self:?}")
            }
        })*
    };
}
shown_as_debug!(bool, u8, i8, i16, u16, i32, u64, usize, f32, Option<u16>);

impl Shown for Option<std::time::Instant> {
    fn shown(&self) -> String {
        self.is_some().to_string()
    }
}

impl Shown for Option<(u16, std::time::Instant)> {
    fn shown(&self) -> String {
        format!("{:?}", self.map(|(v, _)| v))
    }
}

/// Every field the radio functions can write through their host (the one list,
/// `with_radio_host_fields!`), and the desktop's own fields that its hooks write: the PTT
/// latches, the Amplitec step held, the frequencies waiting for their readback, the VRX
/// frequencies, modes and filters, the audio switches, the Yaesu switches and the spectrum's own
/// state. Not here, seen only through the commands their hooks send: the state of the TUNE
/// button (`toggle_thetis_tune`) and the band memories (`midi_band_step_for`).
fn fields(app: &SdrRemoteApp) -> Vec<String> {
    let mut out = Vec::new();
    macro_rules! host {
        ($(($get:ident, $set:ident): $t:ty),* $(,)?) => {
            $(out.push(format!("{}={}", stringify!($get), Shown::shown(&app.$get)));)*
        };
    }
    sdr_remote_logic::with_radio_host_fields!(host);
    macro_rules! own {
        ($($f:ident),* ; $($t:ident),*) => {
            $(out.push(format!("{}={:?}", stringify!($f), app.$f));)*
            $(out.push(format!("{}={}", stringify!($t), app.$t.is_some()));)*
        };
    }
    own!(
        thetis_latches, yaesu_latches, surface_amplitec_in_use, pending_freq, rx2_pending_freq, yaesu_pending_freq,
        yaesu2_pending_freq, vrx1_freq_hz, vrx2_freq_hz, auto_ref_enabled, rx2_auto_ref_enabled, yaesu_feature_toggles,
        yaesu_feature_levels, yaesu2_feature_toggles, yaesu2_feature_levels, vrx1_mode, vrx2_mode, vrx1_filter_low_hz,
        vrx1_filter_high_hz, vrx2_filter_low_hz, vrx2_filter_high_hz, rx1_enabled, rx2_enabled, vrx1_enabled, vrx2_enabled,
        vrx1_spectrum_zoom, vrx1_pan, vrx1_ref_db, vrx1_auto_ref, vrx1_range_db, vrx2_spectrum_zoom, vrx2_pan, vrx2_ref_db,
        vrx2_auto_ref, vrx2_range_db, yaesu_enabled, yaesu2_enabled, recording, playing, rx1_force_full_tuning, rx2_force_full_tuning;
        pending_freq_at, rx2_pending_freq_at, yaesu_pending_freq_at, yaesu2_pending_freq_at, zoom_pan_changed_at,
        rx2_zoom_pan_changed_at
    );
    // A switch waiting for its readback: what it waits for, not when.
    out.push(format!("rx1_enabled_pending={:?}", app.rx1_enabled_pending.map(|(_, on)| on)));
    out.push(format!("rx2_enabled_pending={:?}", app.rx2_enabled_pending.map(|(_, on)| on)));
    out
}

/// The settings files next to the test exe, held by one test at a time. They are the same files
/// for every test that makes an app, and the tests run side by side: another test's keys can save
/// them between this test's removing them and its new app loading them, so the app would start
/// from what they saved. Asked for by `app()`, so a test without it does not compile; when it
/// goes, the files go too, before the next test gets them.
pub(super) struct SettingsFile(#[allow(dead_code)] std::sync::MutexGuard<'static, ()>);

pub(super) fn settings_file() -> SettingsFile {
    static FILE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    // A test that failed while holding it leaves it poisoned; the file is still one file.
    SettingsFile(FILE.lock().unwrap_or_else(|e| e.into_inner()))
}

impl Drop for SettingsFile {
    fn drop(&mut self) {
        remove_settings();
    }
}

/// A new app, with no settings file next to the test (the audio switches save one), and
/// what it sent on its start taken away.
pub(super) fn app(_file: &SettingsFile) -> (SdrRemoteApp, UnboundedReceiver<sdr_remote_logic::commands::Command>) {
    remove_settings();
    let (_state_tx, state_rx) = tokio::sync::watch::channel(sdr_remote_logic::state::RadioState::default());
    let (cmd_tx, mut cmd_rx) = tokio::sync::mpsc::unbounded_channel();
    let sidetone = std::sync::Arc::new(sdr_remote_logic::sidetone::Sidetone::new(Default::default()));
    let mut app = SdrRemoteApp::new(state_rx, cmd_tx, Default::default(), None, sidetone, sdr_remote_logic::tx_tap::TxTap::new());
    // The first start opens the wizard, and under it no key of a panel does anything.
    app.wizard_state = None;
    while cmd_rx.try_recv().is_ok() {}
    (app, cmd_rx)
}

/// The client's settings and the panel file (which `app()` loads too).
fn remove_settings() {
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::fs::remove_file(exe.with_file_name(super::config::config_file_name()));
    }
    if let Some(panel) = super::surface_screen::surface_file() {
        let _ = std::fs::remove_file(panel);
    }
}

/// At rest the MIDI PTT is held (pressed while the key is down); with every device connected it
/// is a toggle. Set here, not left to the settings' default, so both ways are recorded.
fn set(app: &mut SdrRemoteApp, connected: bool) {
    app.midi_ptt_toggle_mode = connected;
    if connected {
        live(app);
    }
}

/// Everything connected and on, each twin (RX1 and RX2, VRX1 and 2, radio 1 and 2) on values of its own, so
/// a function that reads or writes its twin's field shows. One for both records: what a function does and
/// what it shows are recorded in the same station.
pub(super) fn live(app: &mut SdrRemoteApp) {
    app.connected = true;
    app.thetis_configured = true;
    app.power_on = true;
    app.rx1_enabled = true;
    app.rx2_enabled = false;
    app.rx2_present = true;
    // RX1
    app.frequency_hz = 14_200_000;
    app.mode = 1;
    app.filter_low_hz = 100;
    app.filter_high_hz = 2_800;
    app.nr_level = 2;
    app.agc_mode = 3;
    app.agc_gain = 80;
    app.nb_enable = true;
    app.anf_on = true;
    app.apf_enable = false;
    app.sql_enable = true;
    app.sql_level = 20;
    app.vfo_lock = false;
    app.vfo_a_volume = 0.5;
    app.spectrum_zoom = 2.0;
    app.spectrum_range_db = 80.0;
    app.smeter = -73.0;
    // RX2
    app.rx2_frequency_hz = 7_100_000;
    app.rx2_mode = 7;
    app.rx2_filter_low_hz = 200;
    app.rx2_filter_high_hz = 3_000;
    app.rx2_nr_level = 4;
    app.rx2_agc_mode = 1;
    app.rx2_agc_gain = 60;
    app.rx2_nb_level = 0;
    app.rx2_anf_on = false;
    app.rx2_apf_enable = true;
    app.rx2_sql_enable = false;
    app.rx2_sql_level = 40;
    app.rx2_vfo_lock = true;
    app.vfo_b_volume = 0.25;
    app.rx2_spectrum_zoom = 4.0;
    app.rx2_spectrum_range_db = 100.0;
    app.rx2_smeter = -97.0;
    // VRX
    app.vrx1_enabled = true;
    app.vrx1_freq_hz = 14_100_000;
    app.vrx1_mode = 1;
    app.vrx1_volume = 0.3;
    app.vrx2_enabled = false;
    app.vrx2_freq_hz = 7_050_000;
    app.vrx2_mode = 2;
    app.vrx2_volume = 0.7;
    // The levels, and a recording to play; nothing ticked to record (that would name this folder)
    app.capture_level = 0.9;
    app.playback_level = 0.1;
    app.playback_level_rx2 = 0.2;
    app.playback_level_vrx1 = 0.3;
    app.playback_level_vrx2 = 0.4;
    app.playback_level_yaesu = 0.5;
    app.playback_level_yaesu2 = 0.6;
    app.rec_rx1 = false;
    app.last_recorded = vec![("RX1".to_string(), "rx1.wav".to_string())];
    app.play_ticked = vec![true];
    // Radio 1 and 2
    app.radios_known = true;
    app.yaesu_configured = true;
    app.yaesu2_configured = true;
    app.yaesu_connected = true;
    app.yaesu_enabled = true;
    app.state_heard = [true; 3];
    app.yaesu_freq_a = 14_074_000;
    app.yaesu_mode = 1;
    app.yaesu_volume = 0.4;
    app.yaesu_rf_gain = 100;
    app.yaesu_radio_mic_gain = 50;
    app.yaesu_squelch = 10;
    app.yaesu_rf_power = 50;
    app.yaesu_tx_power_max = 100;
    app.yaesu_scan_active = false;
    app.yaesu_split_active = true;
    app.yaesu_tuner_state = 1;
    app.yaesu_smeter = 120;
    app.yaesu_feature_toggles = 0b0000_0101 | 1 << 21;
    app.yaesu_in_memory_mode = true;
    app.yaesu_feature_levels[6] = 2;
    app.yaesu_feature_levels[7] = 1;
    app.yaesu2_connected = true;
    app.yaesu2_enabled = false;
    app.yaesu2_freq_a = 145_500_000;
    app.yaesu2_mode = 4;
    app.yaesu2_volume = 0.6;
    app.yaesu2_rf_gain = 200;
    app.yaesu2_radio_mic_gain = 30;
    app.yaesu2_squelch = 40;
    app.yaesu2_rf_power = 20;
    app.yaesu2_tx_power_max = 50;
    app.yaesu2_scan = true;
    app.yaesu2_split = false;
    app.yaesu2_tuner_state = 2;
    app.yaesu2_smeter = 60;
    app.yaesu2_feature_toggles = 0b0000_1010 | 1 << 22;
    app.yaesu2_feature_levels[6] = 3;
    app.yaesu2_feature_levels[7] = 2;
    // The rest of the station
    app.amplitec_connected = true;
    app.amplitec_switch_a = 2;
    app.amplitec_switch_b = 3;
    app.tuner_connected = true;
    app.tuner_can_tune = true;
    app.spe_connected = true;
    app.spe_state = 2;
    app.spe_active = true;
    app.rf2k_connected = true;
    app.rf2k_operate = true;
    app.rf2k_active = true;
    app.rf2k_antenna_number = 3;
    app.rf2k_band = 5;
    app.rf2k_frequency_khz = 14_200;
    app.rf2k_swr_x100 = 123;
    app.rf2k_temperature_x10 = 385;
    app.rf2k_current_x10 = 124;
    app.rf2k_forward_w = 25;
    app.rf2k_held_power_w = 25;
    app.rf2k_tuner_mode = 4;
    app.rotor_connected = true;
    app.rotor_angle_x10 = 1234;
    app.ub_connected = true;
    app.ub_direction = 1;
    app.ub_frequency_khz = 14_200;
    app.ub_elements_mm = [5_123, 4_987, 0, 0, 0, 0];
    app.rx2_spectrum_ref_db = -35.0;
    (app.vrx2_spectrum_zoom, app.vrx2_range_db, app.vrx2_ref_db) = (16.0, 60.0, -30.0);
    (app.vrx2_filter_low_hz, app.vrx2_filter_high_hz) = (0, 2_375);
    app.tuners_live = sdr_remote_core::tuner_settings::decode_tuners("0;tun_a;1;3.30;2.25;0.5;400;0;4.5;2.00;2.50;0;2|1;Tuner2 (tun_b  loop);1;1.10;3.25;0.7;300;200;3.5;2.90;3.60;0;3");
}

/// The fields of a new app at rest or with every device connected.
fn start(file: &SettingsFile, connected: bool) -> Vec<String> {
    let (mut app, _rx) = app(file);
    set(&mut app, connected);
    fields(&app)
}

/// The record of one function in one state: a line per step, with what was sent and the
/// fields that changed. Every function starts from the same fields (`start`).
fn record(file: &SettingsFile, f: RadioFunction, connected: bool, from: &[String]) -> String {
    let (mut app, mut rx) = app(file);
    set(&mut app, connected);
    // What the app asks for at its start (the spectra its windows want) is not the function's.
    app.sync_rx1_spectrum_ask();
    app.sync_rx2_spectrum_ask();
    while rx.try_recv().is_ok() {}
    let mut out = format!("== {f:?} {}\n", if connected { "live" } else { "rest" });
    let mut last = fields(&app);
    assert_eq!(last, from, "{f:?}: a new app starts elsewhere than the one before");
    // Pressed twice: a switch that turns on instead of over, or a toggled PTT that does not go
    // off again, looks the same as the right one after one press. A step says whether the
    // function took it itself (`run_relative`), for a panel then moves a position function.
    type Step = Box<dyn Fn(&mut SdrRemoteApp) -> String>;
    let steps: [(&str, Step); 9] = [
        ("press", Box::new(move |a| { a.run_press(f, true); String::new() })),
        ("release", Box::new(move |a| { a.run_press(f, false); String::new() })),
        ("press again", Box::new(move |a| { a.run_press(f, true); String::new() })),
        ("release again", Box::new(move |a| { a.run_press(f, false); String::new() })),
        ("at 0", Box::new(move |a| { a.run_absolute(f, 0.0); String::new() })),
        ("at 0.5", Box::new(move |a| { a.run_absolute(f, 0.5); String::new() })),
        ("at 1", Box::new(move |a| { a.run_absolute(f, 1.0); String::new() })),
        ("step +1", Box::new(move |a| format!(" own={}", a.run_relative(f, 1)))),
        ("step -3", Box::new(move |a| format!(" own={}", a.run_relative(f, -3)))),
    ];
    for (name, step) in steps {
        let own = step(&mut app);
        // A function may change a wish that the frame then sends (a spectrum for its window).
        app.sync_rx1_spectrum_ask();
        app.sync_rx2_spectrum_ask();
        let mut sent = Vec::new();
        while let Ok(c) = rx.try_recv() {
            sent.push(format!("{c:?}"));
        }
        let now = fields(&app);
        let changed: Vec<&str> = now.iter().zip(&last).filter(|(n, l)| n != l).map(|(n, _)| n.as_str()).collect();
        out.push_str(&format!("{name}:{own} sent [{}] changed [{}]\n", sent.join(", "), changed.join("; ")));
        last = now;
    }
    out
}

#[test]
fn every_radio_function_does_what_its_record_says() {
    let mut all = String::from("# SPDX-License-Identifier: GPL-2.0-or-later\n# What every radio function does, written by radio_function_record.rs.\n");
    let file = settings_file();
    let starts = [start(&file, false), start(&file, true)];
    for (connected, from) in [false, true].iter().zip(&starts) {
        all.push_str(&format!("start {} {}\n", if *connected { "live" } else { "rest" }, from.join("; ")));
    }
    for f in RadioFunction::ALL {
        for (connected, from) in [false, true].into_iter().zip(&starts) {
            all.push_str(&record(&file, *f, connected, from));
        }
    }
    drop(file);
    if std::env::var_os("THETISLINK_RECORD").is_some() {
        // Written into the source tree, so never on a build machine.
        assert!(std::env::var_os("CI").is_none(), "THETISLINK_RECORD is set with CI: the record is not written on a build machine");
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/ui/radio_function_record.txt");
        std::fs::write(&path, &all).expect("write the record");
        eprintln!("THETISLINK_RECORD: the record was written anew to {}, not compared", path.display());
        return;
    }
    let want: Vec<&str> = RECORD.lines().collect();
    let got: Vec<&str> = all.lines().collect();
    let first = want.iter().zip(&got).position(|(w, g)| w != g);
    assert!(
        first.is_none() && want.len() == got.len(),
        "the radio functions do something else than recorded; first difference at line {}:\n  recorded: {:?}\n  now:      {:?}",
        first.map_or(want.len().min(got.len()) + 1, |i| i + 1),
        first.and_then(|i| want.get(i)),
        first.and_then(|i| got.get(i)),
    );
}

/// Every function that goes round a list (`cycles`) has its arm in `step_cycle`: with every device
/// connected a click either way sends one command, and a key one. A function added to `cycles`
/// without an arm, or the other way, fails here.
#[test]
fn every_cycling_function_steps_either_way() {
    let file = settings_file();
    let cycling: Vec<RadioFunction> = RadioFunction::ALL.iter().copied().filter(|f| f.cycles()).collect();
    assert_eq!(cycling.len(), 13, "{cycling:?}");
    for f in cycling {
        for (what, delta) in [("on", 1i8), ("back", -1)] {
            let (mut app, mut rx) = app(&file);
            set(&mut app, true);
            // The pre-amp only on HF and 6 m, and radio 2 is on 2 m in `live`.
            app.yaesu2_freq_a = 21_074_000;
            assert!(app.run_relative(f, delta), "{f:?} takes the step itself");
            let mut n = 0;
            while rx.try_recv().is_ok() {
                n += 1;
            }
            // A VRX mode sends its mode and the filter that goes with it; which tuner is shown is
            // this client's own.
            let want = match f {
                RadioFunction::Vrx1ModeCycle | RadioFunction::Vrx2ModeCycle => 2,
                RadioFunction::TunerSelect => 0,
                _ => 1,
            };
            assert_eq!(n, want, "{f:?} {what}");
        }
        let (mut app, mut rx) = app(&file);
        set(&mut app, true);
        assert!(app.run_relative(f, 0), "{f:?}");
        assert!(rx.try_recv().is_err(), "{f:?}: a turn of nothing sends nothing");
    }
}

/// An app on a state channel, as the engine feeds it: `state` with `connected` and every radio up.
/// Like `app`, only with the settings file held: the app reads and writes it.
fn app_on_a_channel(
    _file: &SettingsFile,
    state: &sdr_remote_logic::state::RadioState,
) -> (
    SdrRemoteApp,
    tokio::sync::watch::Sender<sdr_remote_logic::state::RadioState>,
    tokio::sync::mpsc::UnboundedReceiver<sdr_remote_logic::commands::Command>,
) {
    let (state_tx, state_rx) = tokio::sync::watch::channel(state.clone());
    let (cmd_tx, rx) = tokio::sync::mpsc::unbounded_channel();
    let sidetone = std::sync::Arc::new(sdr_remote_logic::sidetone::Sidetone::new(Default::default()));
    let app = SdrRemoteApp::new(state_rx, cmd_tx, Default::default(), None, sidetone, sdr_remote_logic::tx_tap::TxTap::new());
    (app, state_tx, rx)
}

/// What a cycling function's value is in the engine's state, and the command it goes out with.
fn cycling_value(f: RadioFunction, s: &mut sdr_remote_logic::state::RadioState) -> &mut u8 {
    match f {
        RadioFunction::ModeCycle => &mut s.mode,
        RadioFunction::Rx2ModeCycle => &mut s.mode_rx2,
        RadioFunction::AgcMode => &mut s.agc_mode,
        RadioFunction::Rx2AgcMode => &mut s.rx2_agc_mode,
        RadioFunction::Radio1ModeCycle => &mut s.yaesu_mode,
        RadioFunction::Radio2ModeCycle => &mut s.yaesu2_mode,
        RadioFunction::Radio1Agc => &mut s.yaesu_feature_levels[6],
        RadioFunction::Radio2Agc => &mut s.yaesu2_feature_levels[6],
        RadioFunction::Radio1Ipo => &mut s.yaesu_feature_levels[7],
        RadioFunction::Radio2Ipo => &mut s.yaesu2_feature_levels[7],
        _ => unreachable!("{f:?}"),
    }
}

fn sent_value(c: &sdr_remote_logic::commands::Command) -> u8 {
    use sdr_remote_logic::commands::Command::*;
    match *c {
        SetMode(m) | SetModeRx2(m) | SetYaesuMode(m) | SetYaesu2Mode(m) => m,
        SetControl(_, v) | SetYaesuControl(_, _, v) => v as u8,
        ref c => panic!("{c:?}"),
    }
}

/// The whole command a cycling function sends for `v`: its slot and control too, not only the number.
fn command_for(f: RadioFunction, v: u8) -> String {
    use sdr_remote_core::protocol::ControlId;
    use sdr_remote_logic::commands::Command::*;
    let c = match f {
        RadioFunction::ModeCycle => SetMode(v),
        RadioFunction::Rx2ModeCycle => SetModeRx2(v),
        RadioFunction::AgcMode => SetControl(ControlId::AgcMode, v as u16),
        RadioFunction::Rx2AgcMode => SetControl(ControlId::Rx2AgcMode, v as u16),
        RadioFunction::Radio1ModeCycle => SetYaesuMode(v),
        RadioFunction::Radio2ModeCycle => SetYaesu2Mode(v),
        RadioFunction::Radio1Agc => SetYaesuControl(0, 6, v as u16),
        RadioFunction::Radio2Agc => SetYaesuControl(1, 6, v as u16),
        RadioFunction::Radio1Ipo => SetYaesuControl(0, 7, v as u16),
        RadioFunction::Radio2Ipo => SetYaesuControl(1, 7, v as u16),
        _ => unreachable!("{f:?}"),
    };
    format!("{c:?}")
}

/// What the app shows for a cycling function.
fn shown(f: RadioFunction, app: &SdrRemoteApp) -> u8 {
    match f {
        RadioFunction::ModeCycle => app.mode,
        RadioFunction::Rx2ModeCycle => app.rx2_mode,
        RadioFunction::AgcMode => app.agc_mode,
        RadioFunction::Rx2AgcMode => app.rx2_agc_mode,
        RadioFunction::Radio1ModeCycle => app.yaesu_mode,
        RadioFunction::Radio2ModeCycle => app.yaesu2_mode,
        RadioFunction::Radio1Agc => app.yaesu_feature_levels[6],
        RadioFunction::Radio2Agc => app.yaesu2_feature_levels[6],
        RadioFunction::Radio1Ipo => app.yaesu_feature_levels[7],
        RadioFunction::Radio2Ipo => app.yaesu2_feature_levels[7],
        _ => unreachable!("{f:?}"),
    }
}

/// What the radio says before a click within a turn.
#[derive(Clone, Copy, Debug)]
enum Says {
    /// The k-th value sent so far (0 the value before the turn), or the newest if there are fewer.
    Sent(usize),
    /// The newest step: the engine's own value of what it just sent.
    Newest,
    /// A value no step of this turn has: a choice made elsewhere.
    Elsewhere,
}

/// A turn on a cycling function steps on from its own last step whatever the radio says meanwhile:
/// the engine's own value of the last step (the SDR mode sets it as it sends), late echoes of any
/// step before, in any order, the value from before the turn, or a choice made elsewhere. Within
/// the hold nothing the radio says is taken; after it, the radio's value is, and the next step goes
/// on from that. Each command whole, and one per click.
#[test]
fn a_turn_steps_on_from_itself_whatever_the_radio_says_meanwhile() {
    use sdr_remote_logic::radio_function::step_in;
    use Says::*;
    let file = settings_file();
    remove_settings();
    for f in [
        RadioFunction::ModeCycle,
        RadioFunction::Rx2ModeCycle,
        RadioFunction::AgcMode,
        RadioFunction::Rx2AgcMode,
        RadioFunction::Radio1ModeCycle,
        RadioFunction::Radio2ModeCycle,
        RadioFunction::Radio1Agc,
        RadioFunction::Radio2Agc,
        RadioFunction::Radio1Ipo,
        RadioFunction::Radio2Ipo,
    ] {
        let list = cycle_of(f);
        let patterns: [&[Says]; 5] = [
            &[Sent(0), Newest, Sent(1), Sent(0), Sent(2), Newest, Sent(3), Sent(1)],
            &[Sent(0), Sent(0), Sent(0), Sent(0), Sent(0), Sent(0), Sent(0), Sent(0)],
            &[Sent(0), Newest, Newest, Sent(2), Sent(1), Sent(3), Sent(2), Newest],
            &[Sent(0), Sent(1), Sent(2), Sent(3), Sent(4), Sent(5), Sent(6), Sent(7)],
            &[Sent(0), Elsewhere, Newest, Elsewhere, Sent(1), Elsewhere, Elsewhere, Sent(2)],
        ];
        let deltas: [i8; 8] = [1, 1, 1, -1, 1, 1, -1, -1];
        for pattern in patterns {
            let mut state = sdr_remote_logic::state::RadioState::default();
            state.connected = true;
            state.session_generation = 1;
            state.yaesu_connected = true;
            state.yaesu2_connected = true;
            (state.rx2_heard, state.yaesu_heard, state.yaesu2_heard) = (true, true, true);
            state.yaesu_freq_a = 14_074_000;
            state.yaesu2_freq_a = 14_074_000;
            *cycling_value(f, &mut state) = 1;
            let (mut app, state_tx, mut rx) = app_on_a_channel(&file, &state);
            app.sync_state();
            let mut sent = vec![1u8];
            let mut ideal = 1u8;
            for (says, delta) in pattern.iter().zip(deltas) {
                let value = match *says {
                    Sent(k) => sent[k.min(sent.len() - 1)],
                    Newest => sent[sent.len() - 1],
                    Elsewhere => *list.iter().find(|v| !sent.contains(v)).unwrap_or(&list[0]),
                };
                *cycling_value(f, &mut state) = value;
                state_tx.send(state.clone()).unwrap();
                app.sync_state();
                while rx.try_recv().is_ok() {}
                assert!(app.run_relative(f, delta), "{f:?}");
                ideal = step_in(&list, ideal, delta as i32);
                let c = rx.try_recv().unwrap_or_else(|_| panic!("{f:?}: a command"));
                assert_eq!(format!("{c:?}"), command_for(f, ideal), "{f:?} {pattern:?}: step {} of {sent:?}", sent.len());
                assert!(rx.try_recv().is_err(), "{f:?}: one command a click");
                sent.push(ideal);
            }
            // The hold over: the radio says a value other than the last step, it is taken, and the
            // next step goes on from it.
            let last = *sent.last().unwrap();
            let radio = *list.iter().find(|&&v| v != last).unwrap();
            for stamp in [&mut app.tci_control_changed_at, &mut app.yaesu_control_changed_at, &mut app.yaesu2_control_changed_at] {
                *stamp = stamp.map(|_| std::time::Instant::now() - std::time::Duration::from_secs(2));
            }
            *cycling_value(f, &mut state) = radio;
            state_tx.send(state.clone()).unwrap();
            app.sync_state();
            assert_eq!(shown(f, &app), radio, "{f:?}: after the hold the radio's value is taken");
            assert!(app.run_relative(f, 1), "{f:?}");
            let c = rx.try_recv().unwrap_or_else(|_| panic!("{f:?}: a command"));
            assert_eq!(format!("{c:?}"), command_for(f, step_in(&list, radio, 1)), "{f:?}: after the hold, from the radio");
        }
    }
}

/// A mode chosen on a key or a screen button holds as a turn does: a click right after goes on from
/// the chosen mode, whatever the radio still says.
#[test]
fn a_chosen_mode_holds_like_a_turn() {
    use sdr_remote_logic::radio_function::step_in;
    let file = settings_file();
    remove_settings();
    let yaesu: Vec<u8> = sdr_remote_surface::MODES.iter().map(|&(m, _)| m).collect();
    for (key, turn) in [
        (RadioFunction::ModeCwU, RadioFunction::ModeCycle),
        (RadioFunction::Rx2ModeCwU, RadioFunction::Rx2ModeCycle),
        (RadioFunction::Radio1ModeCwU, RadioFunction::Radio1ModeCycle),
        (RadioFunction::Radio2ModeCwU, RadioFunction::Radio2ModeCycle),
    ] {
        let mut state = sdr_remote_logic::state::RadioState::default();
        state.connected = true;
        state.session_generation = 1;
        (state.rx2_heard, state.yaesu_heard, state.yaesu2_heard) = (true, true, true);
        state.yaesu_connected = true;
        state.yaesu2_connected = true;
        *cycling_value(turn, &mut state) = 1;
        let (mut app, state_tx, mut rx) = app_on_a_channel(&file, &state);
        app.sync_state();
        while rx.try_recv().is_ok() {}
        app.run_press(key, true);
        // The key's own mode, to its own radio, once.
        let mode = key.mode().expect("a mode key").1;
        let c = rx.try_recv().unwrap_or_else(|_| panic!("{key:?}: a command"));
        assert_eq!(format!("{c:?}"), command_for(turn, mode), "{key:?}: its mode to its radio");
        assert!(rx.try_recv().is_err(), "{key:?}: one command");
        // The radio still says the old mode.
        state_tx.send(state.clone()).unwrap();
        app.sync_state();
        while rx.try_recv().is_ok() {}
        assert_eq!(shown(turn, &app), mode, "{key:?}: the chosen mode holds");
        assert!(app.run_relative(turn, 1), "{turn:?}");
        let c = rx.try_recv().unwrap_or_else(|_| panic!("{turn:?}: a command"));
        let list = if matches!(turn, RadioFunction::ModeCycle | RadioFunction::Rx2ModeCycle) { cycle_of(turn) } else { yaesu.clone() };
        assert_eq!(format!("{c:?}"), command_for(turn, step_in(&list, mode, 1)), "{key:?}: a turn goes on from the chosen mode");
    }
}

/// A band key and a band button on the desktop: a key steps round from where RX1 or RX2 is, and
/// nothing from 0 Hz; every switch saves the settings file, also from outside every band, where no
/// band is kept. Twice, RX1 and RX2.
#[test]
fn a_band_switch_steps_from_where_it_is_and_saves_each_time() {
    use sdr_remote_logic::commands::Command;
    let file = settings_file();
    remove_settings();
    let mut state = sdr_remote_logic::state::RadioState::default();
    (state.connected, state.session_generation, state.thetis_configured, state.rx2_heard, state.rx2_enabled, state.rx2_present) = (true, 1, true, true, true, true);
    let (mut app, _state_tx, mut rx) = app_on_a_channel(&file, &state);
    app.sync_state();
    let file = std::env::current_exe().unwrap().with_file_name(super::config::config_file_name());
    for round in 0..2 {
        for rx2 in [false, true] {
            let up = if rx2 { RadioFunction::Rx2BandUp } else { RadioFunction::BandUp };
            let set = |hz: u64| if rx2 { Command::SetFrequencyRx2(hz) } else { Command::SetFrequency(hz) };
            let tune = |app: &mut SdrRemoteApp, hz: u64| {
                if rx2 { (app.rx2_frequency_hz, app.rx2_pending_freq) = (hz, None) } else { (app.frequency_hz, app.pending_freq) = (hz, None) }
            };
            // From 0 Hz: nothing, and nothing saved.
            tune(&mut app, 0);
            let _ = std::fs::remove_file(&file);
            while rx.try_recv().is_ok() {}
            let saves = super::persistence::CONFIG_SAVES.with(|n| n.get());
            let saved = || super::persistence::CONFIG_SAVES.with(|n| n.get()) - saves;
            app.run_press(up, true);
            app.run_press(up, false);
            assert_eq!(saved(), 0, "round {round}, rx2 {rx2}: no save from 0 Hz");
            assert_eq!(std::iter::from_fn(|| rx.try_recv().ok()).count(), 0, "round {round}, rx2 {rx2}: from 0 Hz");
            assert!(!file.exists(), "round {round}, rx2 {rx2}: nothing saved from 0 Hz");
            // From 40m: to 30m, and saved.
            tune(&mut app, 7_100_000);
            app.run_press(up, true);
            app.run_press(up, false);
            let sent: Vec<String> = std::iter::from_fn(|| rx.try_recv().ok()).map(|c| format!("{c:?}")).collect();
            assert!(sent.contains(&format!("{:?}", set(10_120_000))), "round {round}, rx2 {rx2}: {sent:?}");
            assert!(file.exists(), "round {round}, rx2 {rx2}: saved");
            assert_eq!(saved(), 1, "round {round}, rx2 {rx2}: one save for one switch");
            // Down, round past the bottom, and a knob's three detents at once, each from where
            // it is (no band kept on 6m, 80m and 160m in this app's file).
            let down = if rx2 { RadioFunction::Rx2BandDown } else { RadioFunction::BandDown };
            for (from, step, to) in [(1_900_000u64, None, 50_200_000u64), (50_200_000, Some(1i8), 1_900_000), (14_200_000, Some(-3), 5_354_000)] {
                tune(&mut app, from);
                app.band_mem.retain(|b, _| !matches!(b.as_str(), "160m" | "6m" | "60m"));
                while rx.try_recv().is_ok() {}
                let saves = super::persistence::CONFIG_SAVES.with(|n| n.get());
                let saved = || super::persistence::CONFIG_SAVES.with(|n| n.get()) - saves;
                match step {
                    None => {
                        app.run_press(down, true);
                        app.run_press(down, false);
                    }
                    Some(d) => assert!(app.run_relative(up, d), "round {round}, rx2 {rx2}: a step is the key's own"),
                }
                // A knob's detents are each a switch, through the bands between: one save each.
                let switches = step.map_or(1, |d| u32::from(d.unsigned_abs()));
                assert_eq!(saved(), switches, "round {round}, rx2 {rx2}, from {from} by {step:?}: one save per switch");
                let sent: Vec<String> = std::iter::from_fn(|| rx.try_recv().ok()).map(|c| format!("{c:?}")).collect();
                assert!(sent.contains(&format!("{:?}", set(to))), "round {round}, rx2 {rx2}, from {from} by {step:?}: {sent:?}");
            }
            // From outside every band, by a button and by a key: to a band, and saved, with no
            // band kept for 4.5 MHz.
            let vfo = if rx2 { super::Vfo::B } else { super::Vfo::A };
            for by_key in [false, true] {
                tune(&mut app, 4_500_000);
                let _ = std::fs::remove_file(&file);
                let kept: Vec<_> = app.band_mem.keys().cloned().collect();
                let saves = super::persistence::CONFIG_SAVES.with(|n| n.get());
                if by_key {
                    app.run_press(up, true);
                    app.run_press(up, false);
                } else {
                    app.handle_band_switch(vfo, super::controls::BandClick { label: "20m", default_freq_hz: 14_200_000 });
                }
                let sent: Vec<String> = std::iter::from_fn(|| rx.try_recv().ok()).map(|c| format!("{c:?}")).collect();
                // A key outside every band goes to the first band.
                let &(to, default) = sdr_remote_logic::band_memory::BANDS.iter().find(|b| b.0 == if by_key { "160m" } else { "20m" }).unwrap();
                let hz = app.band_mem.get(to).map_or(default, |m| m.frequency_hz);
                assert!(sent.contains(&format!("{:?}", set(hz))), "round {round}, rx2 {rx2}, key {by_key}: {sent:?}");
                let mut now: Vec<_> = app.band_mem.keys().cloned().collect();
                now.sort();
                let mut kept = kept;
                kept.sort();
                assert_eq!(now, kept, "round {round}, rx2 {rx2}, key {by_key}: no band kept from 4.5 MHz");
                assert!(file.exists(), "round {round}, rx2 {rx2}, key {by_key}: saved from outside every band");
                assert_eq!(super::persistence::CONFIG_SAVES.with(|n| n.get()) - saves, 1, "round {round}, rx2 {rx2}, key {by_key}: one save");
            }
        }
    }
}

/// A band taken back while the SDR transmits: RX1's mode is not sent (the server drops it), and its
/// filter is checked against the mode RX1 keeps, so a filter of the other side is not sent; RX2's
/// mode is sent as at rest. Twice, also with the SDR at rest again.
#[test]
fn a_band_taken_back_during_tx_keeps_rx1_s_mode() {
    use sdr_remote_core::protocol::ControlId;
    use sdr_remote_logic::commands::Command;
    let file = settings_file();
    remove_settings();
    let mut state = sdr_remote_logic::state::RadioState::default();
    (state.connected, state.session_generation, state.rx2_heard, state.mode, state.mode_rx2) = (true, 1, true, 1, 1);
    let (mut app, _state_tx, mut rx) = app_on_a_channel(&file, &state);
    app.sync_state();
    // LSB with an LSB filter, taken back from USB.
    let lsb = super::BandMemory { frequency_hz: 7_074_000, mode: 0, filter_low_hz: -2_800, filter_high_hz: -100, nr_level: 0 };
    app.band_mem.insert("40m".to_string(), lsb);
    for round in 0..2 {
        for (tx, vfo) in [(true, super::Vfo::A), (true, super::Vfo::B), (false, super::Vfo::A)] {
            app.tx_window_open = tx;
            (app.mode, app.rx2_mode) = (1, 1);
            while rx.try_recv().is_ok() {}
            sdr_remote_logic::band_memory::restore(&mut app, matches!(vfo, super::Vfo::B), "40m", 7_000_000);
            let sent: Vec<String> = std::iter::from_fn(|| rx.try_recv().ok()).map(|c| format!("{c:?}")).collect();
            let rx2 = matches!(vfo, super::Vfo::B);
            let mode_sent = sent.iter().any(|c| c.starts_with(if rx2 { "SetModeRx2(0)" } else { "SetMode(0)" }));
            let low = if rx2 { ControlId::Rx2FilterLow } else { ControlId::FilterLow };
            let filter_sent = sent.contains(&format!("{:?}", Command::SetControl(low, (-2_800i16) as u16)));
            let at_rest = !tx || rx2;
            assert_eq!((mode_sent, filter_sent), (at_rest, at_rest), "round {round}, tx {tx}, rx2 {rx2}: {sent:?}");
        }
    }
}

/// A Yaesu's power knob on the desktop, through the real `sync_state`: what it sent holds against
/// the radio's old value, the radio's read-back ends the wait, and a value the radio says after
/// that (turned on the radio itself) shows at once, well inside the 3 s the wait can last. Both
/// radios, twice each.
#[test]
fn a_yaesu_power_shows_the_radio_s_own_change_after_its_read_back() {
    let file = settings_file();
    remove_settings();
    let mut state = sdr_remote_logic::state::RadioState::default();
    (state.connected, state.session_generation) = (true, 1);
    (state.yaesu_connected, state.yaesu2_connected, state.yaesu_heard, state.yaesu2_heard) = (true, true, true, true);
    (state.yaesu_tx_power, state.yaesu2_tx_power) = (40, 40);
    let (mut app, state_tx, mut rx) = app_on_a_channel(&file, &state);
    app.sync_state();
    let past_the_debounce = || Some(std::time::Instant::now() - std::time::Duration::from_millis(1_100));
    for round in 0..2u16 {
        for slot in [0usize, 1] {
            let turn = if slot == 0 { RadioFunction::YaesuRfPower } else { RadioFunction::Radio2RfPower };
            let shown = |app: &SdrRemoteApp| if slot == 0 { app.yaesu_rf_power } else { app.yaesu2_rf_power };
            let says = |state: &mut sdr_remote_logic::state::RadioState, w: u16| {
                let w = u8::try_from(w).unwrap();
                if slot == 0 { state.yaesu_tx_power = w } else { state.yaesu2_tx_power = w }
            };
            let old = shown(&app);
            // A position, as a knob or slider sets it.
            sdr_remote_logic::radio_function::run_absolute(&mut app, turn, 0.5 + 0.2 * f32::from(round) + 0.1 * slot as f32);
            while rx.try_recv().is_ok() {}
            let sent = shown(&app);
            assert_ne!(sent, old, "round {round}: {turn:?} a step");
            // The radio still says the old value, past the sliders' debounce: the sent one holds.
            if slot == 0 { app.yaesu_control_changed_at = past_the_debounce() } else { app.yaesu2_control_changed_at = past_the_debounce() }
            says(&mut state, old);
            state_tx.send(state.clone()).unwrap();
            app.sync_state();
            assert_eq!(shown(&app), sent, "round {round}: {turn:?} holds against the old value");
            // It reads it back, then is turned on the radio: that shows at once.
            for (w, what) in [(sent, "the read-back"), (sent + 7 + round, "the radio's own change")] {
                says(&mut state, w);
                state_tx.send(state.clone()).unwrap();
                app.sync_state();
                assert_eq!(shown(&app), w, "round {round}: {turn:?} {what}");
            }
            assert_eq!(if slot == 0 { app.yaesu_power_pending } else { app.yaesu2_power_pending }, None, "round {round}: {turn:?}");
        }
    }
}

/// A band with a remembered mode, taken back on RX1 or RX2: its mode holds as a chosen one does, so a
/// turn right after goes on from it whatever the radio still says.
#[test]
fn a_band_taken_back_holds_its_mode() {
    use sdr_remote_core::protocol::ControlId;
    use sdr_remote_logic::commands::Command;
    use sdr_remote_logic::radio_function::{step_in, SDR_MODE_CYCLE};
    let file = settings_file();
    remove_settings();
    for (vfo, turn) in [(super::Vfo::A, RadioFunction::ModeCycle), (super::Vfo::B, RadioFunction::Rx2ModeCycle)] {
        let mut state = sdr_remote_logic::state::RadioState::default();
        state.connected = true;
        state.session_generation = 1;
        (state.rx2_heard, state.yaesu_heard, state.yaesu2_heard) = (true, true, true);
        *cycling_value(turn, &mut state) = 1;
        let (mut app, state_tx, mut rx) = app_on_a_channel(&file, &state);
        app.sync_state();
        app.band_mem.insert(
            "40m".to_string(),
            super::BandMemory { frequency_hz: 7_074_000, mode: 7, filter_low_hz: 0, filter_high_hz: 0, nr_level: 0 },
        );
        while rx.try_recv().is_ok() {}
        sdr_remote_logic::band_memory::restore(&mut app, matches!(vfo, super::Vfo::B), "40m", 7_000_000);
        let sent: Vec<String> = std::iter::from_fn(|| rx.try_recv().ok()).map(|c| format!("{c:?}")).collect();
        assert!(sent.contains(&command_for(turn, 7)), "{turn:?}: the band's mode is sent: {sent:?}");
        // The radio still says the old mode.
        state_tx.send(state.clone()).unwrap();
        app.sync_state();
        while rx.try_recv().is_ok() {}
        assert_eq!(shown(turn, &app), 7, "{turn:?}: the band's mode holds");
        assert!(app.run_relative(turn, 1), "{turn:?}");
        let c = rx.try_recv().unwrap_or_else(|_| panic!("{turn:?}: a command"));
        assert_eq!(format!("{c:?}"), command_for(turn, step_in(&SDR_MODE_CYCLE, 7, 1)), "{turn:?}: on from the band's mode");

        // A second band in the same client, with edges that fit its mode: the mode first, then
        // the edges, and the edges hold against the radio as the mode does.
        app.band_mem.insert(
            "20m".to_string(),
            super::BandMemory { frequency_hz: 14_074_000, mode: 1, filter_low_hz: 100, filter_high_hz: 2900, nr_level: 0 },
        );
        while rx.try_recv().is_ok() {}
        sdr_remote_logic::band_memory::restore(&mut app, matches!(vfo, super::Vfo::B), "20m", 14_000_000);
        let sent: Vec<String> = std::iter::from_fn(|| rx.try_recv().ok()).map(|c| format!("{c:?}")).collect();
        let at = |what: &str| sent.iter().position(|c| c == what).unwrap_or_else(|| panic!("{turn:?}: {what} in {sent:?}"));
        let (lo, hi, freq) = match vfo {
            super::Vfo::A => (ControlId::FilterLow, ControlId::FilterHigh, format!("{:?}", Command::SetFrequency(14_074_000))),
            super::Vfo::B => (ControlId::Rx2FilterLow, ControlId::Rx2FilterHigh, format!("{:?}", Command::SetFrequencyRx2(14_074_000))),
        };
        let (mode_at, freq_at) = (at(&command_for(turn, 1)), at(&freq));
        let (lo_at, hi_at) = (at(&format!("{:?}", Command::SetControl(lo, 100))), at(&format!("{:?}", Command::SetControl(hi, 2900))));
        assert!(mode_at < freq_at && freq_at < lo_at && lo_at < hi_at, "{turn:?}: mode, frequency, low, high: {sent:?}");
        let (held, edges) = match vfo {
            super::Vfo::A => (app.filter_changed_at, (app.filter_low_hz, app.filter_high_hz)),
            super::Vfo::B => (app.rx2_filter_changed_at, (app.rx2_filter_low_hz, app.rx2_filter_high_hz)),
        };
        assert!(held.is_some(), "{turn:?}: the edges are held");
        assert_eq!(edges, (100, 2900));
        // The radio says a mode and edges of its own, neither the band's nor the first.
        let mut radio = state.clone();
        *cycling_value(turn, &mut radio) = 4;
        match vfo {
            super::Vfo::A => (radio.filter_low_hz, radio.filter_high_hz) = (200, 2700),
            super::Vfo::B => (radio.filter_rx2_low_hz, radio.filter_rx2_high_hz) = (200, 2700),
        }
        state_tx.send(radio.clone()).unwrap();
        app.sync_state();
        let edges_now = |app: &SdrRemoteApp| match vfo {
            super::Vfo::A => (app.filter_low_hz, app.filter_high_hz),
            super::Vfo::B => (app.rx2_filter_low_hz, app.rx2_filter_high_hz),
        };
        assert_eq!(shown(turn, &app), 1, "{turn:?}: the second band's mode holds");
        assert_eq!(edges_now(&app), (100, 2900), "{turn:?}: the band's edges hold");
        // Once the holds are over, what the radio says is taken.
        let long_ago = std::time::Instant::now() - std::time::Duration::from_secs(5);
        app.tci_control_changed_at = Some(long_ago);
        match vfo {
            super::Vfo::A => app.filter_changed_at = Some(long_ago),
            super::Vfo::B => app.rx2_filter_changed_at = Some(long_ago),
        }
        state_tx.send(radio.clone()).unwrap();
        app.sync_state();
        assert_eq!(shown(turn, &app), 4, "{turn:?}: after the hold, the radio's mode");
        assert_eq!(edges_now(&app), (200, 2700), "{turn:?}: after the hold, the radio's edges");
        // The edges' own hold ends too, without a mode change (which ends it by itself).
        for (held, edges) in [(true, (200, 2700)), (false, (300, 2500))] {
            let stamp = Some(if held { std::time::Instant::now() } else { long_ago });
            match vfo {
                super::Vfo::A => {
                    app.filter_changed_at = stamp;
                    (radio.filter_low_hz, radio.filter_high_hz) = (300, 2500);
                }
                super::Vfo::B => {
                    app.rx2_filter_changed_at = stamp;
                    (radio.filter_rx2_low_hz, radio.filter_rx2_high_hz) = (300, 2500);
                }
            }
            state_tx.send(radio.clone()).unwrap();
            app.sync_state();
            assert_eq!((shown(turn, &app), edges_now(&app)), (4, edges), "{turn:?}: the same mode, held: {held}");
        }
    }
}

/// A memory button sets its frequency always and its mode only while nothing transmits: during
/// TX the server drops the mode, and a mode taken here would be held against the radio. Twice
/// through, in one client.
#[test]
fn a_memory_leaves_the_mode_alone_while_transmitting() {
    use sdr_remote_logic::commands::Command;
    let file = settings_file();
    remove_settings();
    let mut state = sdr_remote_logic::state::RadioState::default();
    state.connected = true;
    state.session_generation = 1;
    *cycling_value(RadioFunction::ModeCycle, &mut state) = 1;
    let (mut app, _state_tx, mut rx) = app_on_a_channel(&file, &state);
    app.sync_state();
    app.memories[0] = super::Memory { frequency_hz: Some(7_074_000), mode: Some(7) };
    for _ in 0..2 {
        app.mode = 1;
        app.tci_control_changed_at = None;
        app.ptt = true;
        while rx.try_recv().is_ok() {}
        app.recall_memory(0);
        let sent: Vec<String> = std::iter::from_fn(|| rx.try_recv().ok()).map(|c| format!("{c:?}")).collect();
        assert!(sent.contains(&format!("{:?}", Command::SetFrequency(7_074_000))), "the frequency: {sent:?}");
        assert!(!sent.contains(&command_for(RadioFunction::ModeCycle, 7)), "no mode while transmitting: {sent:?}");
        assert_eq!((app.mode, app.tci_control_changed_at), (1, None), "nothing taken or held");
        app.ptt = false;
        app.recall_memory(0);
        let sent: Vec<String> = std::iter::from_fn(|| rx.try_recv().ok()).map(|c| format!("{c:?}")).collect();
        assert!(sent.contains(&format!("{:?}", Command::SetFrequency(7_074_000))), "the frequency: {sent:?}");
        assert!(sent.contains(&command_for(RadioFunction::ModeCycle, 7)), "the mode after: {sent:?}");
        assert!(app.mode == 7 && app.tci_control_changed_at.is_some(), "taken and held");
    }
}

/// The list a cycling function goes round.
fn cycle_of(f: RadioFunction) -> Vec<u8> {
    use sdr_remote_logic::radio_function as rf;
    match f {
        RadioFunction::ModeCycle | RadioFunction::Rx2ModeCycle => rf::SDR_MODE_CYCLE.to_vec(),
        RadioFunction::AgcMode | RadioFunction::Rx2AgcMode => rf::SDR_AGC_CYCLE.to_vec(),
        RadioFunction::Radio1ModeCycle | RadioFunction::Radio2ModeCycle => sdr_remote_surface::MODES.iter().map(|&(m, _)| m).collect(),
        RadioFunction::Radio1Agc | RadioFunction::Radio2Agc => rf::YAESU_AGC_CYCLE.to_vec(),
        RadioFunction::Radio1Ipo | RadioFunction::Radio2Ipo => rf::YAESU_IPO_CYCLE.to_vec(),
        _ => unreachable!("{f:?}"),
    }
}

/// A new session lets go of what was set here: a click steps from what the radio says again, on
/// the session counter in `sync_state`, in the same app, with `connected` up all the time (a
/// network switch). For the SDR's hold and each radio's.
#[test]
fn a_new_session_steps_from_the_radio() {
    let file = settings_file();
    remove_settings();
    for f in [RadioFunction::ModeCycle, RadioFunction::Radio1ModeCycle, RadioFunction::Radio2Agc] {
        let mut state = sdr_remote_logic::state::RadioState::default();
        state.connected = true;
        state.session_generation = 1;
        (state.rx2_heard, state.yaesu_heard, state.yaesu2_heard) = (true, true, true);
        state.yaesu_connected = true;
        state.yaesu2_connected = true;
        *cycling_value(f, &mut state) = 1;
        let (mut app, state_tx, mut rx) = app_on_a_channel(&file, &state);
        let mut press = |app: &mut SdrRemoteApp| {
            app.sync_state();
            while rx.try_recv().is_ok() {}
            app.run_press(f, true);
            sent_value(&rx.try_recv().unwrap_or_else(|_| panic!("{f:?}: a command")))
        };
        let list = cycle_of(f);
        let step = |from: u8| sdr_remote_logic::radio_function::step_in(&list, from, 1);
        assert_eq!(press(&mut app), step(1), "{f:?} session 1");
        assert_eq!(press(&mut app), step(step(1)), "{f:?} the same session: on from what it set");
        for generation in [2, 3] {
            state.session_generation = generation;
            state_tx.send(state.clone()).unwrap();
            assert_eq!(press(&mut app), step(1), "{f:?} session {generation}: from the radio, which still says 1");
        }
    }
}

/// A key on an SDR mode outside the list (DSB) does nothing and remembers nothing; a turning
/// control goes to the first or the last of the list.
#[test]
fn a_key_on_a_mode_outside_the_cycle_does_nothing() {
    let file = settings_file();
    let (mut key, mut rx) = app(&file);
    set(&mut key, true);
    key.mode = 2;
    key.run_press(RadioFunction::ModeCycle, true);
    assert!(rx.try_recv().is_err(), "a key on DSB");
    assert!(key.tci_control_changed_at.is_none(), "and holds nothing");
    for (delta, want) in [(1i8, 0u8), (-1, 5)] {
        let (mut app, mut rx) = app(&file);
        set(&mut app, true);
        app.mode = 2;
        assert!(app.run_relative(RadioFunction::ModeCycle, delta));
        assert_eq!(format!("{:?}", rx.try_recv().unwrap()), format!("{:?}", sdr_remote_logic::commands::Command::SetMode(want)), "a turn {delta} from DSB");
    }
}

/// What a panel reads that follows the server as it comes in is taken by the desktop from the one
/// list the app uses too (`panel_follow`): every field of it, each from its own field of the
/// state, round after round in one app with every bool through both states and apart from the
/// others; and nowhere else in `sync_state` is such a field copied by hand.
#[test]
fn the_desktop_follows_the_server_from_the_shared_list() {
    use sdr_remote_logic::radio_state::RadioView;
    // The same values as the list's own test in sdr-remote-logic (`panel_follow`), which also
    // shows that they tell every two bools apart: a test helper cannot cross the crates.
    trait Other {
        fn other(round: u16, idx: u16) -> Self;
    }
    impl Other for bool {
        fn other(round: u16, idx: u16) -> Self {
            let bit = (idx >> (round / 2)) & 1 == 1;
            if round % 2 == 0 { bit } else { !bit }
        }
    }
    impl Other for u8 {
        fn other(round: u16, idx: u16) -> Self {
            ((round * 100 + idx) % 250 + 1) as u8
        }
    }
    impl Other for u16 {
        fn other(round: u16, idx: u16) -> Self {
            round * 100 + idx + 1000
        }
    }
    impl Other for f32 {
        fn other(round: u16, idx: u16) -> Self {
            f32::from(round * 100 + idx) + 0.5
        }
    }
    impl Other for [u16; 6] {
        fn other(round: u16, idx: u16) -> Self {
            let n = round * 100 + idx;
            [n, n + 1, n + 2, n + 3, n + 4, n + 5]
        }
    }
    let file = settings_file();
    let state = sdr_remote_logic::state::RadioState::default();
    let (mut app, state_tx, _rx) = app_on_a_channel(&file, &state);
    macro_rules! check {
        ($(($f:ident): $t:ty),* $(,)?) => {
            for round in 0..12u16 {
                let mut s = state.clone();
                let mut idx = 0u16;
                $( idx += 1; s.$f = <$t as Other>::other(round, idx); )*
                state_tx.send(s).unwrap();
                app.sync_state();
                let mut idx = 0u16;
                $( idx += 1; assert_eq!(RadioView::$f(&app), <$t as Other>::other(round, idx), "{} round {round}", stringify!($f)); )*
            }
        };
    }
    sdr_remote_logic::with_server_followed_fields!(check);

    let src = include_str!("sync_state.rs");
    for f in sdr_remote_logic::panel_follow::FOLLOWED {
        assert!(!src.contains(&format!("self.{f} = state.{f}")), "{f} is copied by hand in sync_state");
    }
    let start = src.find("let state = self.state_rx.borrow().clone();").expect("the state of the frame");
    let follow = src.find("sdr_remote_logic::with_server_followed_fields!(follow);").expect("the shared list");
    assert!(follow > start && src[start..follow].lines().count() < 12, "the list is followed first thing in sync_state");
}

/// The server lets go of the SDR press that started a tune of port A (`ServerReleased` about
/// Thetis): the desktop lets go of the latch that held it and waits for a fresh press, and a
/// refusal about radio one leaves Thetis's latch alone, and the frame after it the mute of a
/// built-in speaker comes off. Two passes on one app, each latch kind
/// once (a panel key and the space bar). The engine's half (`was_about(0)` dropping `ptt`) sits in
/// its packet loop, which no test reaches; its three branches are pinned as code.
#[test]
fn a_server_release_of_thetis_lets_its_latch_go() {
    use sdr_remote_core::protocol::DeniedTarget;
    let file = settings_file();
    let mut state = sdr_remote_logic::state::RadioState::default();
    let (mut app, state_tx, mut rx) = app_on_a_channel(&file, &state);
    app.sync_state();
    app.thetis_ptt_allowed = true;
    app.spike_protection = true;
    for pass in 0..2 {
        for space in [false, true] {
            let hold = |app: &mut SdrRemoteApp| if space { app.thetis_latches.space = true } else { app.thetis_latches.surface = true };
            let held = |app: &SdrRemoteApp| if space { app.thetis_latches.space } else { app.thetis_latches.surface };
            hold(&mut app);
            // Transmitting, the speaker muted.
            app.drive_ptt();
            assert!(app.playback_mute_sent, "pass {pass}, space {space}: transmits, muted");
            // About radio one: Thetis untouched.
            assert!(state.ptt_denial.apply_refusal([true, true, false], DeniedTarget::Radio1, true));
            state_tx.send(state.clone()).unwrap();
            app.sync_state();
            assert!(held(&app) && !app.thetis_latches.needs_new_press, "pass {pass}, space {space}: radio one's refusal leaves the SDR");
            // About Thetis, the server letting go.
            assert!(state.ptt_denial.apply_refusal([true, false, false], DeniedTarget::Thetis, true));
            state_tx.send(state.clone()).unwrap();
            app.sync_state();
            assert!(!app.thetis_latches.intent().want_tx(), "pass {pass}, space {space}: the SDR is let go");
            if space {
                assert!(app.thetis_latches.needs_new_press, "pass {pass}: the held space bar waits for a fresh press");
            } else {
                assert!(!held(&app), "pass {pass}: the panel key's latch is cleared");
            }
            // The frame after it: the mute of a built-in speaker comes off, with no click.
            app.drive_ptt();
            assert!(!app.playback_mute_sent, "pass {pass}, space {space}: the mute off the next frame");
            // Let go and settle, as a new press would start from.
            app.thetis_latches = Default::default();
            state.ptt_denial.clear();
            while rx.try_recv().is_ok() {}
        }
    }
}

/// The engine lets go of each transmitter a refusal was about, in its packet loop: pinned, as no
/// test reaches that loop (see `a_server_release_of_thetis_lets_its_latch_go`).
#[test]
fn the_engine_drops_each_transmitter_a_refusal_was_about() {
    let src = sdr_remote_core::source_text::production_code(include_str!("../../../sdr-remote-logic/src/engine.rs"));
    let want = "if state.ptt_denial.was_about(0) {\n                                thetis_ptt = false;\n                                ptt = false;\n                            }\n                            if state.ptt_denial.was_about(1) {\n                                yaesu_ptt = false;\n                            }\n                            if state.ptt_denial.was_about(2) {\n                                yaesu2_ptt = false;\n                            }";
    assert_eq!(src.matches(want).count(), 1);
    assert_eq!(src.matches("state.ptt_denial.was_about(").count(), 3);
}
