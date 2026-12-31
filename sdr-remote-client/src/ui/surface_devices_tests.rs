// SPDX-License-Identifier: GPL-2.0-or-later
//! The panel keys and knobs of the devices, worked as the panel does: an input event goes in, and
//! what is sent to the server and what goes to the screens is looked at. Above all what runs
//! motors (the Ultrabeam) or switches an amplifier.

use sdr_remote_logic::panel_look::PanelView;
use sdr_remote_logic::ptt_intent::PttSource;
use sdr_remote_logic::radio_function::RadioHost;
use sdr_remote_logic::radio_state::RadioView;
use super::radio_function_record::{app, live, settings_file, SettingsFile};
use super::SdrRemoteApp;
use super::surface_screen::{CutAnswer, CutAsk, WindowCut};
use crate::surface::SurfaceEvent;
use sdr_remote_logic::commands::Command;
use sdr_remote_surface::mapping::SurfaceConfig;
use sdr_remote_surface::masterhub::Module;
use sdr_remote_surface::render::{MeterView, ScreenContent, Strip};
use sdr_remote_surface::{InputValue, RadioFunction};
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};
use tokio::sync::mpsc::UnboundedReceiver;

/// The client with a keypad, a knob module and a dial, fed by the test instead of by the USB bus.
struct Panel {
    app: SdrRemoteApp,
    sent: UnboundedReceiver<Command>,
    events: Sender<SurfaceEvent>,
    ctx: egui::Context,
    /// Whether what the test changed goes out before an input (`mark`); off in a test of what a
    /// press does in the frame of a change, before the panels show it.
    shows_first: bool,
}

impl Panel {
    fn new(file: &SettingsFile, config: &str) -> Self {
        let (mut app, sent) = app(file);
        live(&mut app);
        let (config, unread) = SurfaceConfig::parse(config);
        assert!(unread.is_empty(), "{unread:?}");
        app.surface_config = config;
        app.surface_modules = vec![("P1".into(), Module::Keypad, true), ("K1".into(), Module::Knob, true), ("D1".into(), Module::Dial, true)];
        let (events, rx) = std::sync::mpsc::channel();
        app.surface.event_rx = rx;
        let mut panel = Self { app, sent, events, ctx: egui::Context::default(), shows_first: true };
        panel.frame();
        panel.sent();
        panel
    }

    /// Every module of the test that is not open, open as one written at once
    /// (`open_written_for_test`); a test that opens one itself decides what it has on it.
    fn open_all(&self) {
        for (serial, _, _) in &self.app.surface_modules {
            self.app.surface.open_written_for_test(serial);
        }
    }

    /// Up to which output a module has what it was sent on it, as an input read now carries it:
    /// what the test changed since the last frame first goes out, for between a change and a
    /// hand on the panel there are always frames.
    fn mark(&mut self, serial: &str) -> u64 {
        self.open_all();
        if self.shows_first {
            self.app.surface_update_outputs();
        }
        self.app.surface.shown(serial)
    }

    fn frame(&mut self) {
        self.open_all();
        self.app.process_surface_events(&self.ctx);
        self.app.sync_rx1_spectrum_ask();
        self.app.sync_rx2_spectrum_ask();
    }

    fn input(&mut self, serial: &str, control: &str, value: InputValue) {
        let shown = self.mark(serial);
        self.events.send(SurfaceEvent::Input { serial: serial.into(), control: control.into(), value, shown, others: self.app.surface.others(serial) }).unwrap();
        self.frame();
    }

    /// The PTT of transmitter `target` held or not, and the frame that decides on it.
    fn hold_ptt(&mut self, target: u8, on: bool) {
        self.latch(target, on);
        self.app.drive_ptt();
    }

    /// That PTT held or not, before the frame that decides on it.
    fn latch(&mut self, target: u8, on: bool) {
        self.app.tx_latches(target).0.midi = on;
    }

    fn turn(&mut self, control: &str, steps: i8) {
        self.input("K1", control, InputValue::Relative(steps));
    }

    fn press(&mut self, serial: &str, control: &str) {
        self.input(serial, control, InputValue::Press(true));
        self.input(serial, control, InputValue::Press(false));
    }

    fn sent(&mut self) -> Vec<String> {
        let mut out = Vec::new();
        while let Ok(c) = self.sent.try_recv() {
            out.push(format!("{c:?}"));
        }
        out
    }

    /// What went to a key of the keypad, or to the dial (`D1`, 0).
    fn screen(&mut self, serial: &str, screen: u8) -> ScreenContent {
        self.frame();
        self.app.surface_memory.sent.screens[&(serial.to_string(), screen)].clone()
    }

    /// The choice as if it was made this long ago.
    fn chosen_ago(&mut self, ago: Duration) {
        let (khz, _) = self.app.ub_chosen.expect("a choice");
        self.app.ub_chosen = Some((khz, Instant::now().checked_sub(ago).unwrap()));
    }
}

/// Knob 0 chooses a frequency and shows on key 0, which has nothing of its own; knob 1 a band, on
/// key 1 whose own function is a band; key 2 confirms; key 3 is a PTT that knob 2 shows on; the
/// dial turns the band.
const ULTRABEAM: &str = "option:layered_displays:1\nmasterhub:K1:knob0:ultrabeam_step\ndisplay:K1:knob0:P1:key0\n\
    masterhub:K1:knob1:ultrabeam_band\ndisplay:K1:knob1:P1:key1\nmasterhub:P1:key1:ultrabeam_6m\nmasterhub:P1:key2:ultrabeam_go\n\
    masterhub:K1:knob2:ultrabeam_band\ndisplay:K1:knob2:P1:key3\nmasterhub:P1:key3:ptt\nmasterhub:D1:dial:ultrabeam_band\nlayerkey:P1:key4:menu\nready:menu\n";

/// A turn sends nothing; a press on the screen that shows the choice, on its own key or on the
/// dial sends it once, and twice through the same. The motors run on nothing else.
#[test]
fn the_ultrabeam_moves_only_when_its_choice_is_confirmed() {
    let file = settings_file();
    let mut p = Panel::new(&file, ULTRABEAM);
    for _ in 0..2 {
        p.app.ub_frequency_khz = 14_200;
        p.turn("knob0", 2);
        assert_eq!(p.sent(), Vec::<String>::new(), "turning");
        assert_eq!(p.screen("P1", 0).value, "14250 kHz");
        p.press("P1", "key0");
        assert_eq!(p.sent(), ["UbSetFrequency(14250, 1)"], "the press on its screen");
        p.press("P1", "key0");
        assert_eq!(p.sent(), Vec::<String>::new(), "confirmed once");
        p.turn("knob1", 1);
        assert_eq!(p.screen("P1", 1).value, "17m");
        p.press("P1", "key1");
        assert_eq!(p.sent(), ["UbSetFrequency(18118, 1)"], "the choice it shows, not the key's own band");
        p.press("P1", "key1");
        assert_eq!(p.sent(), ["UbSetFrequency(50150, 1)"], "its own band again");
        p.turn("knob0", -1);
        p.press("P1", "key2");
        assert_eq!(p.sent(), ["UbSetFrequency(14175, 1)"], "the confirming key");
        p.input("D1", "dial", InputValue::Relative(-1));
        assert_eq!(p.screen("D1", 0).value, "30m");
        p.press("D1", "dialpress");
        assert_eq!(p.sent(), ["UbSetFrequency(10125, 1)"], "the dial's own press");
    }
}

/// The choice blinks: in sight the first half after a turn, then dark, then in sight, on every
/// screen that shows it and on no other; after the choice the screens are as before.
#[test]
fn the_choice_blinks_until_it_is_confirmed_or_lapses() {
    let file = settings_file();
    let mut p = Panel::new(&file, ULTRABEAM);
    let half = Duration::from_millis(super::surface_screen::BLINK_HALF_MS as u64);
    let before = p.screen("P1", 2);
    for _ in 0..2 {
        p.turn("knob0", 1);
        for (ago, dark) in [(Duration::ZERO, false), (half + half / 4, true), (half * 2 + half / 4, false), (half * 3 + half / 4, true)] {
            p.chosen_ago(ago);
            for key in [0u8, 1, 2] {
                let c = p.screen("P1", key);
                assert_eq!(c.title.is_empty() && c.value.is_empty(), dark, "key {key}, {ago:?}: {c:?}");
            }
            assert!(!p.screen("P1", 3).title.is_empty(), "the PTT key stays");
        }
        // Ten seconds without a press: as it was, and a press then sends nothing.
        p.chosen_ago(Duration::from_secs(10));
        assert_eq!(p.screen("P1", 2), before);
        assert_eq!(p.app.ub_chosen, None);
        p.press("P1", "key0");
        p.press("P1", "key2");
        assert_eq!(p.sent(), Vec::<String>::new(), "lapsed");
        // Just before that it still stands.
        p.turn("knob0", 1);
        p.chosen_ago(Duration::from_millis(9_500));
        p.press("P1", "key2");
        assert_eq!(p.sent(), ["UbSetFrequency(14225, 1)"]);
    }
}

/// Everything that takes the choice's screen or its antenna away ends it, so no later press runs
/// the motors to a frequency nobody sees any more.
#[test]
fn a_choice_does_not_outlive_its_screen() {
    let file = settings_file();
    type Way = (&'static str, fn(&mut Panel));
    let ways: [Way; 7] = [
        ("another layer", |p| p.press("P1", "key4")),
        ("the module is gone", |p| {
            p.events.send(SurfaceEvent::Gone { serial: "K1".into() }).unwrap();
            p.frame();
        }),
        ("the antenna on another key", |p| {
            p.app.run_press(RadioFunction::Ultrabeam180, true);
            p.sent();
        }),
        ("the mapping changed", |p| p.app.surface_release_ptt("mapping changed")),
        ("a band key", |p| {
            p.app.run_press(RadioFunction::UltrabeamBand6m, true);
            p.sent();
        }),
        ("the sync key", |p| {
            p.app.run_press(RadioFunction::UltrabeamSync, true);
            assert_eq!(p.sent().len(), 1, "it was sent");
        }),
        ("a button of the devices tab", |p| {
            p.app.ub_set(7_100, 0);
            p.sent();
        }),
    ];
    for (what, way) in ways {
        let mut p = Panel::new(&file, ULTRABEAM);
        p.turn("knob0", 1);
        assert!(p.app.ub_chosen.is_some(), "{what}");
        way(&mut p);
        assert_eq!(p.app.ub_chosen, None, "{what}");
        p.app.run_press(RadioFunction::UltrabeamGo, true);
        assert_eq!(p.sent(), Vec::<String>::new(), "{what}");
    }
}

/// The choice goes with the link and with the antenna, through the state as it comes in, and does
/// not come back with the next session.
#[test]
fn a_choice_goes_with_the_link_and_the_antenna() {
    use sdr_remote_logic::state::RadioState;
    let file = settings_file();
    let mut p = Panel::new(&file, ULTRABEAM);
    let (tx, rx) = tokio::sync::watch::channel(RadioState::default());
    p.app.state_rx = rx;
    let mut there = RadioState::default();
    (there.connected, there.ub_connected, there.ub_frequency_khz) = (true, true, 14_200);
    let (mut no_link, mut no_antenna) = (there.clone(), there.clone());
    no_link.connected = false;
    no_antenna.ub_connected = false;
    for gone in [&no_link, &no_antenna, &no_link, &no_antenna] {
        tx.send(there.clone()).unwrap();
        p.app.sync_state();
        p.turn("knob0", 1);
        p.app.sync_state();
        assert!(p.app.ub_chosen.is_some(), "it stands while both are there");
        tx.send(gone.clone()).unwrap();
        p.app.sync_state();
        assert_eq!(p.app.ub_chosen, None);
        tx.send(there.clone()).unwrap();
        p.app.sync_state();
        p.sent();
        p.press("P1", "key2");
        assert_eq!(p.sent(), Vec::<String>::new(), "nothing to confirm in the next session");
    }
}

/// A PTT key on whose screen a choosing knob shows stays a PTT key.
#[test]
fn a_ptt_key_never_confirms_a_choice() {
    let file = settings_file();
    let mut p = Panel::new(&file, ULTRABEAM);
    p.turn("knob2", 1);
    p.input("P1", "key3", InputValue::Press(true));
    assert!(p.app.thetis_latches.surface, "it transmits");
    assert_eq!(p.sent().iter().filter(|c| c.starts_with("UbSet")).count(), 0);
    p.input("P1", "key3", InputValue::Press(false));
    assert!(!p.app.thetis_latches.surface, "and lets go");
}

/// The tuner keys of the RF2K-S send only when TL's own buttons do: each thing that must hold taken
/// away by itself, with the key greyed out. Bypass needs no manual mode.
#[test]
fn the_rf2k_tuner_keys_follow_the_buttons() {
    let file = settings_file();
    let mut p = Panel::new(&file, "masterhub:P1:key0:rf2k_tuner_bypass\nmasterhub:P1:key1:rf2k_tuner_reset\nmasterhub:P1:key2:rf2k_tuner_store\n");
    type Change = (&'static str, fn(&mut SdrRemoteApp), [bool; 3]);
    let changes: [Change; 6] = [
        ("allowed", |_| {}, [true, true, true]),
        ("in operate", |a| a.rf2k_operate = true, [false, false, false]),
        ("30 W through it", |a| a.rf2k_forward_w = 30, [false, false, false]),
        ("29 W", |a| a.rf2k_forward_w = 29, [true, true, true]),
        ("tuner on auto", |a| a.rf2k_tuner_mode = 4, [true, false, false]),
        ("not there", |a| a.rf2k_connected = false, [false, false, false]),
    ];
    let commands = ["Rf2kTunerBypass(true)", "Rf2kTunerReset", "Rf2kTunerStore"];
    for _ in 0..2 {
        for (what, change, works) in changes {
            (p.app.rf2k_connected, p.app.rf2k_operate, p.app.rf2k_forward_w, p.app.rf2k_tuner_mode) = (true, false, 0, 2);
            change(&mut p.app);
            for key in 0..3u8 {
                let c = p.screen("P1", key);
                let grey = c.icon_off || !p.app.rf2k_connected;
                assert_eq!(grey, !works[key as usize], "{what}, key {key}: {c:?}");
                if key > 0 && p.app.rf2k_connected {
                    assert_eq!(c.colour == [55, 55, 60], grey, "{what}, the colour of key {key}: {c:?}");
                }
                p.press("P1", &format!("key{key}"));
                let want: Vec<&str> = works[key as usize].then_some(commands[key as usize]).into_iter().collect();
                assert_eq!(p.sent(), want, "{what}, key {key}");
            }
        }
        (p.app.rf2k_connected, p.app.rf2k_operate, p.app.rf2k_forward_w, p.app.rf2k_tuner_mode) = (true, false, 0, 1);
        p.press("P1", "key0");
        assert_eq!(p.sent(), ["Rf2kTunerBypass(false)"], "out of bypass again");
    }
}

/// The antenna toggle goes between the two chosen, from anything else to the first of them, and
/// each antenna key lights on its own antenna only.
#[test]
fn the_rf2k_antenna_keys() {
    let file = settings_file();
    let mut p = Panel::new(&file, "option:rf2k_antennas:2:ext\nmasterhub:P1:key0:rf2k_ant_toggle\n");
    let on = |p: &mut Panel, antenna: u8| (p.app.rf2k_antenna_type, p.app.rf2k_antenna_number) = if antenna == 5 { (1, 2) } else { (0, antenna) };
    for (from, to, shows) in [(2, "Rf2kAntExt", "Ant 2"), (5, "Rf2kAnt2", "Ext"), (4, "Rf2kAnt2", "Ant 4"), (2, "Rf2kAntExt", "Ant 2")] {
        on(&mut p, from);
        assert_eq!(p.screen("P1", 0).value, shows);
        p.press("P1", "key0");
        assert_eq!(p.sent(), [to], "from {from}");
        let lit: Vec<u8> = RadioFunction::ALL.iter().filter(|f| f.rf2k_antenna().is_some() && p.app.is_on(**f) == Some(true)).filter_map(|f| f.rf2k_antenna()).collect();
        assert_eq!(lit, [from], "one antenna lit");
    }
}

/// A tuner setting steps on from its own last step, shows it at once, and goes to the server once
/// when the turning rests; turning another setting sends the first before it.
#[test]
fn a_turned_tuner_setting_goes_out_when_it_rests() {
    let file = settings_file();
    let mut p = Panel::new(&file, "masterhub:K1:knob0:tuner_threshold\nmasterhub:K1:knob1:tuner_tuned_below\n");
    let rest = super::radio_state::TUNER_TURN_REST;
    let rested = |p: &mut Panel| {
        p.app.surface_tuner_turned_at = Instant::now().checked_sub(rest);
        p.frame();
    };
    for start in [2.25f32, 3.0] {
        p.app.tuners_live[0].values[0] = start;
        p.app.tuner_edit = None;
        for _ in 0..3 {
            p.turn("knob0", 1);
        }
        assert_eq!(p.sent(), Vec::<String>::new(), "still turning");
        let want = format!("{:.2}", start + 0.15);
        assert_eq!(p.app.value_text(RadioFunction::TunerThreshold), Some(format!("{want} V")));
        rested(&mut p);
        let sent = p.sent();
        assert!(sent.len() == 1 && sent[0].contains("Threshold") && sent[0].contains(want.trim_end_matches('0')), "{sent:?}");
        p.frame();
        assert_eq!(p.sent(), Vec::<String>::new(), "once");
    }
    p.app.tuner_edit = None;
    p.turn("knob0", -1);
    p.turn("knob1", 1);
    let sent = p.sent();
    assert!(sent.len() == 1 && sent[0].contains("Threshold"), "the first goes before the second: {sent:?}");
    rested(&mut p);
    let sent = p.sent();
    assert!(sent.len() == 1 && sent[0].contains("TunedBelow"), "{sent:?}");
    // The other tuner is chosen while the first is turned, and the turning goes on: each gets its
    // own value.
    p.app.tuner_edit = None;
    p.turn("knob0", 1);
    p.app.tuner_select(1);
    p.turn("knob0", 1);
    rested(&mut p);
    let sent = p.sent();
    assert!(sent.len() == 2 && sent[0].contains("slot: 0") && sent[1].contains("slot: 1"), "{sent:?}");
    // No tuner: a turn does nothing.
    p.app.tuners_live.clear();
    p.app.tuner_edit = None;
    p.turn("knob0", 1);
    assert_eq!((p.app.tuner_edit, p.app.surface_tuner_turned_at), (None, None));
}

/// The elements key steps through the elements that have a length and asks for them; without any it
/// only asks.
#[test]
fn the_elements_key_shows_each_length() {
    let file = settings_file();
    let mut p = Panel::new(&file, "masterhub:P1:key0:ultrabeam_elements\n");
    for want in ["E1 5123 mm", "E2 4987 mm", "E1 5123 mm"] {
        assert_eq!(p.screen("P1", 0).value, want);
        p.press("P1", "key0");
        assert_eq!(p.sent(), ["UbReadElements"]);
    }
    p.app.ub_elements_mm = [0; 6];
    assert_eq!(p.screen("P1", 0).value, "--");
    p.press("P1", "key0");
    assert_eq!(p.sent(), ["UbReadElements"]);
}

/// The muted look on the dial is the lighter grey on each way to it: its own turn, its own press,
/// and a knob of another module shown on a dial that has nothing of its own; with sound on none.
#[test]
fn a_muted_dial_is_readable_whatever_it_shows() {
    let file = settings_file();
    let muted = [140, 140, 150];
    for config in [
        "masterhub:D1:dial:vfo_a_volume\nmasterhub:D1:dialpress:rx1_audio\ninverse:D1:dialpress:MUTE\n",
        "masterhub:D1:dialpress:rx1_audio\ninverse:D1:dialpress:MUTE\n",
        "option:layered_displays:1\nmasterhub:K1:knob0:vfo_a_volume\nmasterhub:K1:knobpress0:rx1_audio\ninverse:K1:knobpress0:MUTE\ndisplay:K1:knob0:D1:dial\n",
    ] {
        let mut p = Panel::new(&file, config);
        for _ in 0..2 {
            p.app.rx1_enabled = false;
            let c = p.screen("D1", 0);
            assert_eq!((c.value.as_str(), c.colour), ("MUTE", muted), "{config}");
            p.app.rx1_enabled = true;
            let c = p.screen("D1", 0);
            assert!(c.value != "MUTE" && c.colour != muted, "{config}: {c:?}");
        }
    }
}

/// A radio by its type only while the server has one in that slot in this session: one 991A with
/// the other slot empty (the server then sends the 991A's code for it too), a lost session, and a
/// next one with another radio.
#[test]
fn a_radio_is_named_for_this_session_only() {
    use sdr_remote_logic::state::RadioState;
    let file = settings_file();
    let (mut app, _sent) = app(&file);
    let (tx, rx) = tokio::sync::watch::channel(RadioState::default());
    app.state_rx = rx;
    let names = |app: &mut SdrRemoteApp, state: &RadioState| {
        tx.send(state.clone()).unwrap();
        app.sync_state();
        [app.radio_named("Radio1 PTT"), app.radio_named("Radio2 PTT"), app.radio_named("PTT"), app.radio_names().group_title("Yaesu 1"), app.radio_names().group_title("RX1")]
    };
    let none = ["Radio1 PTT", "Radio2 PTT", "PTT", "Yaesu 1", "RX1"];
    let mut state = RadioState::default();
    state.connected = true;
    assert_eq!(names(&mut app, &state), none, "nothing said yet");
    for (model, name) in [(0, "FT991A"), (1, "FTX-1")] {
        (state.connected, state.radios_known, state.yaesu_configured, state.yaesu_model, state.yaesu2_model) = (true, true, true, model, 0);
        let one = [format!("{name} PTT"), "Radio2 PTT".into(), "PTT".into(), format!("Yaesu 1: {name}"), "RX1".into()];
        assert_eq!(names(&mut app, &state), one, "the second slot empty");
        let _ = state.forget_session();
        assert_eq!(names(&mut app, &state), none, "the session is gone");
        state.connected = true;
        assert_eq!(names(&mut app, &state), none, "back, the radios not said yet");
    }
    (state.radios_known, state.yaesu_configured, state.yaesu2_configured) = (true, true, true);
    (state.yaesu_model, state.yaesu2_model) = (1, 1);
    assert_eq!(names(&mut app, &state), none, "two of one type");
    state.yaesu_model = 0;
    assert_eq!(names(&mut app, &state)[..2], ["FT991A PTT", "FTX-1 PTT"]);
}

impl Panel {
    /// Inputs that all wait when the next frame comes.
    fn at_once(&mut self, inputs: &[(&str, &str, InputValue)]) {
        self.open_all();
        if self.shows_first {
            self.app.surface_update_outputs();
        }
        for (serial, control, value) in inputs {
            let shown = self.app.surface.shown(serial);
            self.events.send(SurfaceEvent::Input { serial: serial.to_string(), control: control.to_string(), value: *value, shown, others: self.app.surface.others(serial) }).unwrap();
        }
        self.frame();
    }
}

/// A press confirms only the choice its screen showed. One that lapsed, or that changed in the same
/// frame, moves nothing: the key does not do its own band either.
#[test]
fn a_press_confirms_only_what_the_screen_showed() {
    let file = settings_file();
    let mut p = Panel::new(&file, ULTRABEAM);
    // What a press does in the frame of a change, before the panels show it.
    p.shows_first = false;
    let none = Vec::<String>::new();
    let press = InputValue::Press(true);
    for _ in 0..2 {
        p.app.ub_frequency_khz = 14_200;
        // Key 1 shows 17m, its own band is 6m; the choice lapses before the frame of the press.
        p.turn("knob1", 1);
        assert_eq!(p.screen("P1", 1).value, "17m");
        p.chosen_ago(Duration::from_secs(10));
        p.press("P1", "key1");
        assert_eq!(p.sent(), none, "lapsed as it was pressed");
        p.press("P1", "key1");
        assert_eq!(p.sent(), ["UbSetFrequency(50150, 1)"], "its own band, now that it shows it");
        // A turn and a press in one frame, on the screen, the confirming key and the dial.
        for (knob, turn, serial, key) in [("K1", "knob0", "P1", "key0"), ("K1", "knob1", "P1", "key1"), ("K1", "knob0", "P1", "key2"), ("D1", "dial", "D1", "dialpress")] {
            p.turn("knob0", 1);
            p.sent();
            p.at_once(&[(knob, turn, InputValue::Relative(1)), (serial, key, press)]);
            assert_eq!(p.sent(), none, "{serial} {key}: not shown yet");
            p.press(serial, key);
            assert_eq!(p.sent().len(), 1, "{serial} {key}: shown now");
            assert_eq!(p.app.ub_chosen, None);
        }
    }
}

/// The Go key and the dial confirm what their panel wrote, not what was made for it: a choice
/// made and on no screen of the panel yet is not gone to by the Go key, and three presses of a dial whose
/// choice is not on it yet confirm nothing, nor start learning: what its press does changed and is
/// not on it. Written, each confirms once. Twice on one app.
#[test]
fn the_go_key_and_the_dial_confirm_only_what_is_written() {
    let file = settings_file();
    let mut p = Panel::new(&file, ULTRABEAM);
    let open = ["P1", "D1"].map(|serial| (serial, p.app.surface.open_for_test(serial)));
    let written = |p: &mut Panel| {
        p.frame();
        for (serial, rx) in &open {
            if let Some(n) = rx.try_iter().map(|(n, _)| n).max() {
                p.app.surface.set_shown_for_test(serial, n);
            }
        }
    };
    let ub = |p: &mut Panel| p.sent().into_iter().filter(|c| c.starts_with("UbSet")).count();
    written(&mut p);
    for pass in 0..2 {
        p.app.ub_frequency_khz = 14_200;
        // Another band, so no screen of the panel shows the choice before it is written: the dial
        // shows a band, and the same band is the same picture.
        p.turn("knob1", 1);
        p.frame();
        p.press("P1", "key2");
        assert_eq!(ub(&mut p), 0, "pass {pass}: the Go key, the choice on no screen of its panel yet");
        written(&mut p);
        p.press("P1", "key2");
        assert_eq!(ub(&mut p), 1, "pass {pass}: on it, Go goes");
        written(&mut p);
        p.app.surface_dial_clicks.clear();
        p.input("D1", "dial", InputValue::Relative(1));
        p.frame();
        for _ in 0..3 {
            p.press("D1", "dialpress");
        }
        assert!(p.app.surface_dial_learn.is_none(), "pass {pass}: three presses on a dial that shows no choice yet do not learn");
        assert_eq!(ub(&mut p), 0, "pass {pass}: and confirm nothing");
        // Another, written.
        p.app.surface_dial_clicks.clear();
        p.input("D1", "dial", InputValue::Relative(1));
        written(&mut p);
        for _ in 0..3 {
            p.press("D1", "dialpress");
        }
        assert!(p.app.surface_dial_learn.is_none(), "pass {pass}: on the dial, no learning");
        assert_eq!(ub(&mut p), 1, "pass {pass}: the first confirms");
        written(&mut p);
    }
}

/// A dial that shows something else, a note after learning, does not confirm the choice behind it.
#[test]
fn a_note_on_the_dial_hides_the_choice() {
    let file = settings_file();
    let mut p = Panel::new(&file, ULTRABEAM);
    for _ in 0..2 {
        p.app.surface_dial_note = Some(("D1".to_string(), None, Instant::now()));
        p.input("D1", "dial", InputValue::Relative(1));
        p.input("D1", "dialpress", InputValue::Press(true));
        p.input("D1", "dialpress", InputValue::Press(false));
        assert_eq!(p.sent(), Vec::<String>::new(), "the note is on the dial");
        assert!(p.app.ub_chosen.is_some());
        p.app.surface_dial_note = None;
        p.frame();
        p.press("D1", "dialpress");
        assert_eq!(p.sent().len(), 1, "the choice is on the dial");
    }
}

/// A dial whose press is a PTT does not blink as if the press confirmed: it shows where the
/// antenna is, and the press transmits. The choice still confirms on a key that shows it.
#[test]
fn a_dial_with_a_ptt_does_not_show_a_choice() {
    let file = settings_file();
    for toggle in [false, true] {
        let mut p = Panel::new(&file, "masterhub:D1:dial:ultrabeam_band\nmasterhub:D1:dialpress:ptt\nmasterhub:P1:key2:ultrabeam_go\n");
        p.app.surface_config.ptt_toggle = toggle;
        for _ in 0..2 {
            p.app.ub_frequency_khz = 14_200;
            // Three presses of it in a row would start learning on it.
            p.app.surface_dial_clicks.clear();
            p.input("D1", "dial", InputValue::Relative(1));
            for ago in [0, 900, 1_600] {
                p.chosen_ago(Duration::from_millis(ago));
                assert_eq!(p.screen("D1", 0).value, "20m", "{ago} ms: where the antenna is, not blinking");
            }
            p.input("D1", "dialpress", InputValue::Press(true));
            assert!(p.app.thetis_latches.surface, "it transmits");
            p.input("D1", "dialpress", InputValue::Press(false));
            if toggle {
                assert!(p.app.thetis_latches.surface);
                p.press("D1", "dialpress");
            }
            assert!(!p.app.thetis_latches.surface, "and lets go");
            assert_eq!(p.sent().iter().filter(|c| c.starts_with("UbSet")).count(), 0);
            p.chosen_ago(Duration::ZERO);
            assert_eq!(p.screen("P1", 2).value, "18118 kHz");
            p.press("P1", "key2");
            assert_eq!(p.sent(), ["UbSetFrequency(18118, 1)"]);
        }
    }
}

/// A next session that comes without a state in between that says the last one went (a network
/// switch, another station with a tuner in the same slot) takes nothing over that was not sent.
#[test]
fn a_new_session_drops_what_was_not_sent() {
    use sdr_remote_logic::state::RadioState;
    let file = settings_file();
    let mut p = Panel::new(&file, "masterhub:K1:knob0:ultrabeam_step\nmasterhub:K1:knob1:tuner_threshold\nmasterhub:P1:key2:ultrabeam_go\n");
    let (tx, rx) = tokio::sync::watch::channel(RadioState::default());
    p.app.state_rx = rx;
    let mut there = RadioState::default();
    (there.connected, there.ub_connected, there.ub_frequency_khz) = (true, true, 14_200);
    there.tuners_live = p.app.tuners_live.clone();
    for pass in 0..2 {
        there.session_generation += 1;
        tx.send(there.clone()).unwrap();
        p.app.sync_state();
        for new_session in [false, true] {
            p.turn("knob0", 1);
            p.turn("knob1", 1);
            p.sent();
            there.session_generation += new_session as u64;
            tx.send(there.clone()).unwrap();
            p.app.sync_state();
            p.sent();
            if p.app.surface_tuner_turned_at.is_some() {
                p.app.surface_tuner_turned_at = Instant::now().checked_sub(super::radio_state::TUNER_TURN_REST);
            }
            p.frame();
            p.press("P1", "key2");
            let shown = p.app.value_text(RadioFunction::TunerThreshold);
            assert_eq!(shown.as_deref() == Some("2.25 V"), new_session, "the server's own value: {shown:?}");
            let sent: Vec<String> = p.sent().into_iter().filter(|c| c.starts_with("UbSet") || c.starts_with("TunerSetting")).collect();
            assert_eq!(sent.len(), if new_session { 0 } else { 2 }, "pass {pass}, new session {new_session}: {sent:?}");
        }
    }
    // What the server says about the air reaches the RF2K-S antenna keys.
    (there.rf2k_connected, there.amplitec_connected) = (true, true);
    for on_the_air in [false, true, false] {
        there.server_tx = on_the_air;
        tx.send(there.clone()).unwrap();
        p.app.sync_state();
        assert_eq!((p.app.rf2k_antenna_usable(), p.app.amplitec_usable()), (!on_the_air, !on_the_air));
    }
}

/// While the Yaesu on Amplitec port B transmits, as the server says, port B's keys are greyed and
/// send nothing, and port A's are not touched by it; the devices tab reads the same rule. Twice, and
/// a new session starts it over.
#[test]
fn port_b_waits_while_the_yaesu_on_it_transmits() {
    let file = settings_file();
    let mut p = Panel::new(&file, "masterhub:P1:key0:amplitec_a1\nmasterhub:P1:key1:amplitec_b1\nmasterhub:P1:key2:amplitec_b_step\nmasterhub:K1:knob0:amplitec_b_step\nmasterhub:K1:knob1:amplitec_a_step\n");
    let mut there = sdr_remote_logic::state::RadioState::default();
    (there.connected, there.amplitec_connected, there.amplitec_switch_a, there.amplitec_switch_b) = (true, true, 2, 3);
    let (tx, rx) = tokio::sync::watch::channel(there.clone());
    p.app.state_rx = rx;
    for pass in 0..2 {
        for on_air in [false, true, false] {
            there.amplitec_b_on_air = on_air;
            tx.send(there.clone()).unwrap();
            p.app.sync_state();
            p.sent();
            assert_eq!((p.app.amplitec_port_usable(false), p.app.amplitec_port_usable(true)), (true, !on_air), "pass {pass}, on the air {on_air}");
            assert!(!p.screen("P1", 0).icon_off, "pass {pass}: port A's key");
            assert_eq!(p.screen("P1", 1).icon_off, on_air, "pass {pass}: port B's key");
            assert_eq!(p.screen("P1", 2).icon_off, on_air, "pass {pass}: port B's step");
            p.press("P1", "key0");
            p.press("P1", "key1");
            let sent: Vec<String> = p.sent().into_iter().filter(|c| c.starts_with("SetAmplitec")).collect();
            let want: Vec<String> = if on_air { vec!["SetAmplitecSwitchA(1)".into()] } else { vec!["SetAmplitecSwitchA(1)".into(), "SetAmplitecSwitchB(1)".into()] };
            assert_eq!(sent, want, "pass {pass}, on the air {on_air}");
            // B's step, pressed and turned, waits too; A's step turned (down: up is B's antenna) does not.
            p.press("P1", "key2");
            p.turn("knob0", 1);
            let stepped: Vec<String> = p.sent().into_iter().filter(|c| c.starts_with("SetAmplitecSwitchB")).collect();
            assert_eq!(stepped.is_empty(), on_air, "pass {pass}, on the air {on_air}: B's step: {stepped:?}");
            p.turn("knob1", -1);
            let a_stepped: Vec<String> = p.sent().into_iter().filter(|c| c.starts_with("SetAmplitecSwitch")).collect();
            assert!(a_stepped.iter().all(|c| c.starts_with("SetAmplitecSwitchA")) && !a_stepped.is_empty(), "pass {pass}, on the air {on_air}: A's step: {a_stepped:?}");
        }
    }
    // The devices tab reads the same rule for its two rows of antenna buttons.
    let tab = sdr_remote_core::source_text::production_code(include_str!("devices.rs"));
    assert_eq!(tab.matches("let (may_switch_a, may_switch_b) = (self.amplitec_port_usable(false), self.amplitec_port_usable(true));").count(), 1);
    assert_eq!(tab.matches("antenna_button(ui, may_switch_a,").count(), 1);
    assert_eq!(tab.matches("antenna_button(ui, may_switch_b,").count(), 1);
    // The engine reads the server's bit in the Amplitec arm of the equipment packet.
    let engine = sdr_remote_core::source_text::production_code(include_str!("../../../sdr-remote-logic/src/engine.rs"));
    let arm = &engine[engine.find("Ok(Packet::EquipmentStatus(eq)) => {").unwrap()..];
    let arm = &arm[arm.find("DeviceType::Amplitec6x2 => {").unwrap()..];
    let head = "DeviceType::Amplitec6x2 => {".len();
    let arm = &arm[..head + arm[head..].find("DeviceType::").unwrap()];
    assert_eq!(arm.matches("state.amplitec_b_on_air = eq.b_on_air;").count(), 1, "read in the Amplitec arm");
    // A new session: nothing of the last one's air.
    there.amplitec_b_on_air = true;
    let mut fresh = there.clone();
    let _ = fresh.forget_session();
    assert!(!fresh.amplitec_b_on_air);
}

/// A PTT key whose carrier tunes says "Tune", each of its own transmitter only, and its frequency
/// again once the tune is over; the Tune key is grey while A's antenna has no StockCorner and
/// nothing tunes. As the server says, read in the tuner arm; nothing of it in a new session. Twice.
#[test]
fn a_tune_shows_on_its_ptt_key_and_a_tune_key_without_a_stockcorner_is_grey() {
    use sdr_remote_logic::state::RadioState;
    let file = settings_file();
    let mut p = Panel::new(&file, "masterhub:P1:key0:ptt\nmasterhub:P1:key1:yaesu_ptt\nmasterhub:P1:key2:radio2_ptt\nmasterhub:P1:key3:tuner_tune\n");
    (p.app.frequency_hz, p.app.tuner_connected, p.app.tuner_can_tune, p.app.tuner_state, p.app.surface_tune_asked_at) = (7_100_000, true, true, 0, None);
    const GREY: [u8; 3] = [55, 55, 60];
    let shown = |p: &mut Panel| [0u8, 1, 2].map(|k| p.screen("P1", k).value == sdr_remote_logic::radio_state::TUNE_PTT_TEXT);
    for pass in 0..2 {
        assert_eq!(shown(&mut p), [false; 3], "pass {pass}: no tune");
        for (whose, want) in [(0u8, [true, false, false]), (1, [false, true, false]), (2, [false, false, true])] {
            p.app.tune_ptt = Some(whose);
            assert_eq!(shown(&mut p), want, "pass {pass}: the tune of {whose}");
        }
        p.app.tune_ptt = None;
        assert_eq!(p.screen("P1", 0).value, "7.100.000", "pass {pass}: the frequency again");
        // Red without a tune, as before; grey while A has none.
        let red = p.screen("P1", 3).colour;
        assert_ne!(red, GREY, "pass {pass}: not tuned: red");
        p.app.tuner_a_none = true;
        assert_eq!(p.screen("P1", 3).colour, GREY, "pass {pass}: A has none: grey");
        p.app.tuner_state = 1;
        assert_eq!(p.screen("P1", 3).value, "tuning", "pass {pass}: B's tune runs");
        (p.app.tuner_state, p.app.tuner_a_none) = (0, false);
    }
    // The engine reads both in the tuner arm of the equipment packet.
    let engine = sdr_remote_core::source_text::production_code(include_str!("../../../sdr-remote-logic/src/engine.rs"));
    let arm = &engine[engine.find("state.tuner_can_tune = eq.switch_b != 0;").unwrap()..];
    assert!(arm.starts_with("state.tuner_can_tune = eq.switch_b != 0;\n                                    state.tuner_a_none = eq.tuner_shows.a_no_tuner;\n                                    state.tune_ptt = eq.tuner_shows.tune_ptt;\n"));
    // The desktop takes both from the state, each once.
    let sync = sdr_remote_core::source_text::production_code(include_str!("sync_state.rs"));
    assert_eq!(sync.matches("        self.tuner_a_none = state.tuner_a_none;\n        self.tune_ptt = state.tune_ptt;\n").count(), 1);
    assert_eq!((sync.matches("self.tuner_a_none =").count(), sync.matches("self.tune_ptt =").count()), (1, 1));
    // A new session: nothing of the last one's tune.
    let mut there = RadioState::default();
    (there.tuner_a_none, there.tune_ptt) = (true, Some(1));
    let _ = there.forget_session();
    assert_eq!((there.tuner_a_none, there.tune_ptt), (false, None));
}

/// The StockCorner's Tune key goes where `tune_key_at` puts it: by the SDR in the top bar for A's,
/// beside the PTT in the window of the Yaesu on port B for B's; one look and one press for all three; the engine
/// reads where from the tuner packet and the desktop takes it from the state. Twice.
#[test]
fn the_tune_key_goes_by_the_ptt_it_waits_for() {
    let engine = sdr_remote_core::source_text::production_code(include_str!("../../../sdr-remote-logic/src/engine.rs"));
    assert_eq!(engine.matches("state.tune_ptt = eq.tuner_shows.tune_ptt;\n                                    state.tune_at = eq.tuner_shows.tune_at;\n").count(), 1);
    let sync = sdr_remote_core::source_text::production_code(include_str!("sync_state.rs"));
    assert_eq!(sync.matches("self.tune_at = state.tune_at;").count(), 1);
    let update = sdr_remote_core::source_text::production_code(include_str!("update.rs"));
    assert_eq!(update.matches("if self.tune_key_at().sdr {\n                    self.stockcorner_tune_key(ui, false);\n                }").count(), 1, "the top bar's, for A's");
    // In each Yaesu window: under the audio key, in the same column, after that window's own PTT.
    let windows = sdr_remote_core::source_text::production_code(include_str!("popouts.rs"));
    for (slot, enabled) in [(0, "yaesu_enabled"), (1, "yaesu2_enabled")] {
        let audio = windows.find(&format!("ui, self.{enabled}, self.connected,")).expect("the window's audio key");
        let key = windows.find(&format!("if self.tune_key_at().yaesu({slot}) {{\n                        self.stockcorner_tune_key(ui, true);\n                    }}\n                }});")).expect("the window's StockCorner key");
        let column = windows[..audio].rfind("ui.vertical(|ui| {").expect("one column");
        let ptt = windows[..column].rfind(&format!("self.yaesu_ptt_face({slot}, ")).expect("the window's PTT");
        assert!(ptt < column && column < audio && audio < key, "Yaesu {}: PTT, then audio and the key under it", slot + 1);
        assert!(!windows[ptt + 1..key].contains("self.yaesu_ptt_face("), "Yaesu {}: beside its own PTT", slot + 1);
        // In the audio key's column: no other `Ui` opened between them, whatever its name, and the
        // column not closed between them.
        assert!(!windows[audio..key].contains("|ui| {") && !windows[audio..key].contains("\n                });"), "Yaesu {}: in the audio key's column", slot + 1);
        assert!(!windows[ptt..key].contains("\n            });"), "Yaesu {}: still in the PTT's row", slot + 1);
    }
    // No own rule beside the one, over every file of the screens without its comments, but the
    // test-only ones: those `mod.rs` hooks in under `#[cfg(test)]` (read from there, not guessed
    // from a name). A Tune is sent, and whether it can be is read, only in `devices.rs` (the key
    // and the Tuner tab); `midi_screen.rs` names the function in its list. A name stands alone
    // when no letter, digit or `_` is on either side of it (`TunerTunedBelow` is another), and
    // a call in any spelling (`Self::stockcorner_tune_key(self, ..)`) counts.
    let tests_only: Vec<String> = include_str!("mod.rs").split("#[cfg(test)]\nmod ").skip(1).map(|m| format!("{}.rs", &m[..m.find(';').expect("a mod line")])).collect();
    assert!(tests_only.len() >= 4 && tests_only.iter().all(|m| !m.contains(['\n', ' '])), "{tests_only:?}");
    let mut files = Vec::new();
    sdr_remote_core::source_text::rust_files(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src").join("ui"), &mut files);
    let ident = |c: char| c.is_alphanumeric() || c == '_';
    let alone = |code: &str, name: &str| code.match_indices(name).filter(|(i, _)| !code[i + name.len()..].starts_with(ident) && !code[..*i].ends_with(ident)).count();
    let mut tunes = Vec::new();
    let mut reads = Vec::new();
    let mut draws = Vec::new();
    for f in &files {
        let name = f.file_name().unwrap().to_string_lossy().to_string();
        if tests_only.contains(&name) {
            continue;
        }
        let code = sdr_remote_core::source_text::without_line_comments(&sdr_remote_core::source_text::production_code(&std::fs::read_to_string(f).unwrap()));
        if alone(&code, "TunerTune") > 0 {
            tunes.push((name.clone(), alone(&code, "TunerTune")));
        }
        if alone(&code, "tuner_can_tune") > 0 {
            reads.push((name.clone(), alone(&code, "tuner_can_tune")));
        }
        if alone(&code, "stockcorner_tune_key") > 0 {
            draws.push((name, alone(&code, "stockcorner_tune_key")));
        }
    }
    tunes.sort();
    reads.sort();
    draws.sort();
    assert_eq!(tunes, [("devices.rs".to_string(), 2), ("midi_screen.rs".to_string(), 1)], "a Tune sent only by the key and the Tuner tab, and named in the MIDI list");
    // (Copied from the state in `sync_state.rs` by `with_server_followed_fields!`, the list of
    // `panel_follow` in the logic, so not under its own name there.)
    assert_eq!(reads, [("app_state.rs".to_string(), 1), ("devices.rs".to_string(), 3), ("mod.rs".to_string(), 1)], "whether it can tune: the field and its start, and read only by `tune_key_at` and the Tuner tab");
    assert_eq!(draws, [("devices.rs".to_string(), 1), ("popouts.rs".to_string(), 2), ("update.rs".to_string(), 1)], "the key itself, drawn three times: the top bar and the two Yaesu windows");
    // The key: its words and its hover by where it stands, and a press while it tunes stops it.
    let devices = sdr_remote_core::source_text::production_code(include_str!("devices.rs"));
    let key = &devices[devices.find("pub(super) fn stockcorner_tune_key(").expect("the key")..];
    let key = &key[..key.find("\n    }\n").expect("its end")];
    assert!(key.contains("let hover = if small { rust_i18n::t!(\"yaesu_stockcorner_tune_hover\") } else { rust_i18n::t!(\"main_tune_hover\") };"), "port B's words in the Yaesu panel, A's in the top bar");
    for (sc, main) in [("yaesu_sc_tune_tuning", "main_tune_tuning"), ("yaesu_sc_tune_ok", "main_tune_ok"), ("yaesu_sc_tune_failed", "main_tune_failed"), ("yaesu_sc_tune", "main_tune")] {
        assert!(key.contains(&format!("if small {{ rust_i18n::t!(\"{sc}\") }} else {{ rust_i18n::t!(\"{main}\") }}")), "{sc}: the small one is no second \"Tune\" beside the radio's ATU");
    }
    assert!(key.contains("if self.tuner_state == 1 {\n                let _ = self.cmd_tx.send(Command::TunerAbort);\n            } else {\n                let _ = self.cmd_tx.send(Command::TunerTune);\n            }"), "again while it tunes: stop");
    // Through the app: what the server says is where the desktop draws it. Twice, with a change between.
    use sdr_remote_core::protocol::TuneAt;
    let file = settings_file();
    let (mut app, _sent) = app(&file);
    (app.tuner_can_tune, app.tuner_connected) = (true, true);
    for pass in 0..2 {
        app.tune_at = Some(TuneAt { sdr: false, yaesu: Some(2) });
        let k = app.tune_key_at();
        assert_eq!((k.sdr, k.yaesu(0), k.yaesu(1)), (false, false, true), "pass {pass}: B's StockCorner, Yaesu 2 on B");
        app.tune_at = Some(TuneAt { sdr: true, yaesu: None });
        let k = app.tune_key_at();
        assert_eq!((k.sdr, k.yaesu(0), k.yaesu(1)), (true, false, false), "pass {pass}: A's");
        app.tune_at = None;
        assert!(app.tune_key_at().sdr, "pass {pass}: a server of before: by the SDR");
    }
}

/// The filter edges set here right before a new session are the last one's: the server's count at once,
/// and a tune asked for in the last session is not shown. Within a session they hold. Twice.
#[test]
fn a_new_session_takes_the_filter_of_the_server() {
    use sdr_remote_logic::state::RadioState;
    let file = settings_file();
    let mut p = Panel::new(&file, "masterhub:P1:key0:ptt\n");
    let mut there = RadioState::default();
    there.connected = true;
    (there.mode, there.mode_rx2) = (p.app.mode, p.app.rx2_mode);
    (there.filter_low_hz, there.filter_high_hz, there.filter_rx2_low_hz, there.filter_rx2_high_hz) = (200, 2700, 300, 2500);
    let (tx, rx) = tokio::sync::watch::channel(there.clone());
    p.app.state_rx = rx;
    for pass in 0..2 {
        for new_session in [false, true] {
            let now = Some(Instant::now());
            (p.app.filter_low_hz, p.app.filter_high_hz, p.app.filter_changed_at) = (100, 2900, now);
            (p.app.rx2_filter_low_hz, p.app.rx2_filter_high_hz, p.app.rx2_filter_changed_at) = (100, 2900, now);
            p.app.surface_tune_asked_at = now;
            there.session_generation += u64::from(new_session);
            tx.send(there.clone()).unwrap();
            p.app.sync_state();
            let shown = ((p.app.filter_low_hz, p.app.filter_high_hz), (p.app.rx2_filter_low_hz, p.app.rx2_filter_high_hz), p.app.tuner_tuning());
            let want = if new_session { ((200, 2700), (300, 2500), false) } else { ((100, 2900), (100, 2900), true) };
            assert_eq!(shown, want, "pass {pass}, new session {new_session}");
        }
    }
}

/// "Follow RX bandwidth" is off until chosen, for then the TX filter of the radio software's TX
/// profile stands whatever the RX filter does, and the choice is there at the next start. Twice.
#[test]
fn the_tx_filter_is_left_alone_until_asked_to_follow() {
    let file = settings_file();
    let mut p = Panel::new(&file, "masterhub:P1:key0:ptt\n");
    assert!(!p.app.tx_filter_follow_rx, "off as it starts");
    let mut there = sdr_remote_logic::state::RadioState::default();
    (there.connected, there.tx_filter_supported, there.rx1_filter_heard) = (true, true, true);
    (there.tx_filter_low_hz, there.tx_filter_high_hz, there.filter_low_hz) = (50, 3_000, 150);
    for pass in 0..2 {
        there.session_generation += 1;
        for high in [3_150, 2_700] {
            there.filter_high_hz = high;
            p.app.state_rx = tokio::sync::watch::channel(there.clone()).1;
            p.app.tx_follow_last_send_at = None;
            p.app.sync_state();
            assert!(!p.sent().iter().any(|c| c.starts_with("SetTxFilter")), "pass {pass}: {high}");
            assert_eq!((p.app.tx_filter_low_hz, p.app.tx_filter_high_hz), (50, 3_000), "pass {pass}");
        }
        for on in [true, false] {
            super::config::save_tx_filter_follow_rx(on);
            assert_eq!(super::config::load_config().tx_filter_follow_rx, on, "pass {pass}: kept");
        }
    }
    let screen = include_str!("thetis_screen.rs");
    assert_eq!(screen.matches("save_tx_filter_follow_rx(self.tx_filter_follow_rx);").count(), 1, "the checkbox keeps it");
    assert_eq!(include_str!("app_state.rs").matches("tx_filter_follow_rx: config.tx_filter_follow_rx,").count(), 1);
}

/// With "TX follows RX" a new session sets the TX filter from its own RX filter: not from the edges of
/// the last one while the server did not say them yet, and also when they are the same, for the TX
/// filter of this station may be another. Within a session only a change is sent. Twice.
#[test]
fn the_tx_filter_follows_the_rx_filter_of_this_session() {
    use sdr_remote_logic::state::RadioState;
    let file = settings_file();
    let mut p = Panel::new(&file, "masterhub:P1:key0:ptt\n");
    let mut there = RadioState::default();
    (there.connected, there.tx_filter_supported, there.filter_low_hz, there.filter_high_hz) = (true, true, 200, 2_700);
    let (tx, rx) = tokio::sync::watch::channel(there.clone());
    p.app.state_rx = rx;
    p.app.tx_filter_follow_rx = true;
    let says = |p: &mut Panel, there: &RadioState| {
        // Past the pause between two.
        p.app.tx_follow_last_send_at = None;
        tx.send(there.clone()).unwrap();
        p.app.sync_state();
        p.sent().into_iter().filter(|c| c.starts_with("SetTxFilter")).collect::<Vec<_>>()
    };
    for pass in 0..2 {
        // The first time the same edges as in the session before, the second time others.
        there.session_generation += 1;
        there.rx1_filter_heard = false;
        assert_eq!(says(&mut p, &there), Vec::<String>::new(), "pass {pass}: the edges of the last session");
        // Said, but no filter yet: the radio software has not said its own. Nothing is sent, and
        // it does not count as sent either, for the real one comes within the pause.
        let low = std::mem::take(&mut there.filter_low_hz);
        there.filter_high_hz = 0;
        there.rx1_filter_heard = true;
        assert_eq!(says(&mut p, &there), Vec::<String>::new(), "pass {pass}: 0 to 0 is no filter");
        assert!(p.app.tx_follow_last_send_at.is_none(), "pass {pass}: no pause after nothing");
        there.filter_low_hz = low;
        there.filter_high_hz = 2_700 + pass * 300;
        let ours = format!("SetTxFilter(200, {})", there.filter_high_hz);
        assert_eq!(says(&mut p, &there), [ours], "pass {pass}");
        assert_eq!(says(&mut p, &there), Vec::<String>::new(), "pass {pass}: nothing changed");
        there.session_generation += 1;
        assert_eq!(says(&mut p, &there).len(), 1, "pass {pass}: the same edges in another session");
    }
}

/// The files next to the panel file that a save made a copy of it in, and taken away again.
fn copies_taken() -> Vec<String> {
    let path = super::surface_screen::surface_file().unwrap();
    let name = path.file_stem().unwrap().to_string_lossy().to_string();
    let copies: Vec<_> = std::fs::read_dir(path.parent().unwrap())
        .unwrap()
        .map(|f| f.unwrap().path())
        .filter(|f| *f != path && f.extension().is_some_and(|e| e == "conf") && f.file_name().unwrap().to_string_lossy().starts_with(&name))
        .collect();
    copies
        .into_iter()
        .map(|f| {
            let text = std::fs::read_to_string(&f).unwrap();
            std::fs::remove_file(f).unwrap();
            text
        })
        .collect()
}

/// A save keeps the lines of another panel in a layer of the same name (that is that panel's
/// layer), makes no copy and leaves a PTT held through the panel held. Twice.
#[test]
fn a_save_keeps_another_panels_layer_of_the_same_name() {
    let file = settings_file();
    let text = "layerkey:P1:key0:menu\nin:menu:masterhub:P1:key1:ptt\nready:menu:P1\nmasterhub:P1:key3:ptt\nin:menu:streonor:S1:key1:ptt\n";
    let mut p = Panel::new(&file, text);
    p.app.surface_modules.push(("S1".into(), Module::StreonorS6, true));
    copies_taken();
    for pass in 0..2 {
        p.input("P1", "key3", InputValue::Press(true));
        assert!(p.app.tx_latches(0).0.surface, "pass {pass}: held");
        p.app.save_surface_config();
        assert_eq!((p.app.tx_latches(0).0.surface, copies_taken().len()), (true, 0), "pass {pass}");
        let saved = std::fs::read_to_string(super::surface_screen::surface_file().unwrap()).unwrap();
        assert!(saved.contains("in:menu:streonor:S1:key1:ptt"), "pass {pass}: the S6's menu stays\n{saved}");
        p.input("P1", "key3", InputValue::Press(false));
        assert!(!p.app.tx_latches(0).0.surface, "pass {pass}");
    }
}

/// A panel file that could not be read at the start is replaced only once there is a copy of it; the
/// saves after that make none. Two starts.
#[test]
fn a_file_not_read_at_the_start_is_copied_before_a_save() {
    let file = settings_file();
    let path = super::surface_screen::surface_file().unwrap();
    for n in 0..2 {
        let _ = std::fs::remove_file(&path);
        copies_taken();
        // A folder in its place cannot be read as a file.
        std::fs::create_dir(&path).unwrap();
        let mut p = Panel::new(&file, "masterhub:P1:key0:ptt\n");
        p.app.save_surface_config();
        assert!(path.is_dir(), "still not to be read: nothing replaced");
        std::fs::remove_dir(&path).unwrap();
        let old = format!("masterhub:P1:key{n}:rx2_nr_toggle\n");
        std::fs::write(&path, &old).unwrap();
        for copies in [vec![old], vec![]] {
            p.app.save_surface_config();
            assert_eq!(copies_taken(), copies);
            assert!(std::fs::read_to_string(&path).unwrap().contains("masterhub:P1:key0:ptt"));
        }
    }
    // None there at the start is not one that could not be read: no copy of one put there since.
    let _ = std::fs::remove_file(&path);
    let mut p = Panel::new(&file, "masterhub:P1:key0:ptt\n");
    std::fs::write(&path, "masterhub:P1:key1:ptt\n").unwrap();
    p.app.save_surface_config();
    p.app.save_surface_config();
    assert_eq!(copies_taken(), Vec::<String>::new());
}

/// While the radio software transmits, from here, another client or the radio PC, no Amplitec key,
/// step key or turning control asks for another antenna, and the keys are grey. A Yaesu that
/// transmits does not count. Twice.
#[test]
fn no_amplitec_key_switches_while_the_radio_software_transmits() {
    let file = settings_file();
    let mut p = Panel::new(
        &file,
        "masterhub:P1:key0:amplitec_a5\nmasterhub:P1:key1:amplitec_b6\nmasterhub:P1:key2:amplitec_a_step\nmasterhub:P1:key3:amplitec_b_step\n\
         masterhub:K1:knob0:amplitec_a_step\nmasterhub:K1:knob1:amplitec_b_step\n",
    );
    // Both ports have a free antenna next to theirs.
    (p.app.amplitec_switch_a, p.app.amplitec_switch_b) = (2, 4);
    let all = |p: &mut Panel| {
        for key in ["key0", "key1", "key2", "key3"] {
            p.press("P1", key);
        }
        p.turn("knob0", 1);
        p.turn("knob1", 1);
        p.sent().len()
    };
    for _ in 0..2 {
        assert_eq!(all(&mut p), 6);
        let free: Vec<_> = (0..4).map(|k| p.screen("P1", k).colour).collect();
        for from in 0..3 {
            (p.app.ptt, p.app.other_tx, p.app.radio_transmits) = (from == 0, from == 1, from == 2);
            assert_eq!(all(&mut p), 0, "{from}");
            let grey: Vec<_> = (0..4).map(|k| p.screen("P1", k).colour).collect();
            assert!(grey.iter().all(|c| *c == grey[0]) && grey[2] != free[2], "{from}: {grey:?} {free:?}");
        }
        (p.app.ptt, p.app.other_tx, p.app.radio_transmits) = (false, false, false);
        p.app.yaesu_tx_active = true;
        assert_eq!(all(&mut p), 6, "a Yaesu is not in it");
        p.app.yaesu_tx_active = false;
        p.app.amplitec_connected = false;
        assert_eq!(all(&mut p), 0, "not there");
        p.app.amplitec_connected = true;
    }
}

/// The loudest of one session is not shown in the next, and stays within one. Twice.
#[test]
fn a_level_starts_again_in_a_new_session() {
    use sdr_remote_logic::state::RadioState;
    let file = settings_file();
    let mut p = Panel::new(&file, "masterhub:P1:key0:mic_level\n");
    let (tx, rx) = tokio::sync::watch::channel(RadioState::default());
    p.app.state_rx = rx;
    let mut there = RadioState::default();
    there.connected = true;
    for _ in 0..2 {
        for new_session in [false, true] {
            p.app.capture_level = 0.9;
            p.app.surface_levels.clear();
            assert_eq!(p.screen("P1", 0).value, super::audio_levels::level_text(0.9));
            there.session_generation += u64::from(new_session);
            tx.send(there.clone()).unwrap();
            p.app.sync_state();
            p.app.capture_level = 0.1;
            let want = if new_session { 0.1 } else { 0.9 };
            assert_eq!(p.screen("P1", 0).value, super::audio_levels::level_text(want), "new session {new_session}");
        }
    }
}

/// The tuner functions show and set the tuner the Select key names, whatever the Amplitec does: the
/// first that is there until one is chosen; the choice stays when its board goes, and is not taken to
/// a server that has another tuner in that place. Every function turns its own setting. Twice.
#[test]
fn every_tuner_setting_turns_on_the_chosen_tuner() {
    use sdr_remote_core::tuner_settings::{TunerLive, TunerSetting as T};
    use RadioFunction::{TunerHysteresis, TunerMinPress, TunerMinTune, TunerSelect, TunerThreshold, TunerTune, TunerTunedBelow, TunerYellow};
    let file = settings_file();
    let mut p = Panel::new(&file, "masterhub:K1:knob0:tuner_threshold\nmasterhub:P1:key0:tuner_select\nmasterhub:K1:knob1:tuner_select\n");
    let settings = [(TunerThreshold, T::Threshold, "2.05 V"), (TunerTunedBelow, T::TunedBelow, "4.55 V"), (TunerHysteresis, T::Hysteresis, "0.55 V"), (TunerMinPress, T::MinPress, "410 ms"), (TunerMinTune, T::MinTune, "1100 ms")];
    assert_eq!(RadioFunction::ALL.iter().filter(|f| sdr_remote_logic::radio_function::tuner_setting(**f).is_some()).count(), settings.len());
    // Each setting, the yellow wire and the Select key are of the tuner in `slot`; `None` is none.
    let all_on = |p: &mut Panel, slot: Option<u8>, name: &str, antenna: &str| {
        for t in &mut p.app.tuners_live {
            (t.values, t.yellow_v) = ([2.0, 0.5, 400.0, 1_000.0, 4.5], Some(1.0 + t.slot as f32));
        }
        p.frame();
        let key = p.screen("P1", 0);
        if p.app.available(TunerSelect) {
            assert_eq!((key.title.as_str(), key.value.as_str()), (name, antenna));
        }
        for (f, setting, to) in settings {
            p.app.tuner_edit = None;
            p.app.surface_config.mappings[0].function = f;
            assert_eq!(p.app.available(f), slot.is_some(), "{f:?}");
            p.turn("knob0", 1);
            p.app.tuner_turned_send(true);
            let want: Vec<String> = slot.map(|s| format!("TunerSetting {{ slot: {s}, setting: {setting:?}, ")).into_iter().collect();
            let sent = p.sent();
            assert!(sent.len() == want.len() && sent.iter().zip(&want).all(|(s, w)| s.starts_with(w)), "{f:?}: {sent:?}");
            assert_eq!(p.app.value_text(f).as_deref(), Some(if slot.is_some() { to } else { "--" }), "{f:?}");
        }
        p.app.tuner_edit = None;
        assert_eq!(p.app.value_text(TunerYellow), Some(slot.map_or("--".into(), |s| format!("{}.00 V", s + 1))));
        assert_eq!(p.app.available(TunerYellow), slot.is_some());
    };
    for _ in 0..2 {
        p.app.tuner_choice = None;
        all_on(&mut p, Some(0), "a", "ant 2");
        p.app.tuners_live[0].connected = false;
        all_on(&mut p, Some(1), "b loop", "ant 3");
        p.app.tuners_live[0].connected = true;
        p.press("P1", "key0");
        for (amplitec, a, b) in [(true, 2, 3), (true, 3, 2), (true, 1, 4), (false, 0, 0)] {
            (p.app.amplitec_connected, p.app.amplitec_switch_a, p.app.amplitec_switch_b) = (amplitec, a, b);
            all_on(&mut p, Some(1), "b loop", "ant 3");
            assert_eq!(p.app.available(TunerTune), p.app.tuner_connected, "what tunes is not chosen here");
        }
        // Its board goes: nothing turns, the key still names it, and on it comes back.
        p.app.tuners_live[1].connected = false;
        all_on(&mut p, None, "b loop", "ant 3");
        p.app.tuners_live[1].connected = true;
        all_on(&mut p, Some(1), "b loop", "ant 3");
        // Another server with another tuner in that place, one that does not say where it is.
        let here = p.app.tuners_live.clone();
        (p.app.tuners_live[1].label, p.app.tuners_live[0].position) = ("Tuner2 (tun_c)".into(), None);
        all_on(&mut p, Some(0), "a", "");
        p.app.tuners_live = here;
        // Round, either way, by key and by knob; with one tuner there it stays on that.
        for (go, slot) in [("key", 0), ("key", 1), ("up", 0), ("down", 1), ("down", 0), ("up", 1)] {
            match go {
                "key" => p.press("P1", "key0"),
                _ => p.turn("knob1", if go == "up" { 1 } else { -1 }),
            }
            all_on(&mut p, Some(slot), ["a", "b loop"][slot as usize], ["ant 2", "ant 3"][slot as usize]);
        }
        p.app.tuners_live[0].connected = false;
        p.press("P1", "key0");
        all_on(&mut p, Some(1), "b loop", "ant 3");
        p.app.tuners_live[1].connected = false;
        p.press("P1", "key0");
        assert!(!p.app.available(TunerSelect));
        p.app.tuners_live.iter_mut().for_each(|t| t.connected = true);
        // With three the way counts, also where two have one name; without the link nothing is chosen.
        let two = p.app.tuners_live.clone();
        p.app.tuners_live.push(TunerLive { slot: 2, position: Some(4), ..two[1].clone() });
        p.app.tuner_choice = None;
        for (clicks, slot) in [(1, 1), (1, 2), (1, 0), (-1, 2), (-1, 1), (2, 0)] {
            p.turn("knob1", clicks);
            assert_eq!(p.app.tuner_chosen().map(|t| t.slot), Some(slot), "{clicks}");
        }
        p.app.connected = false;
        p.app.run_press(TunerSelect, true);
        assert_eq!(p.app.tuner_chosen().map(|t| t.slot), Some(0));
        (p.app.connected, p.app.tuners_live) = (true, two);
        assert_eq!(p.sent(), [""; 0], "the choice is this client's own");
    }
}

/// What a module is told of its own settings: the brightness of its screens, its make's without a
/// choice, and of the ring of the base once chosen; once, again at a change and when it is put back. Twice.
#[test]
fn a_panel_gets_its_brightness_whenever_it_appears() {
    use crate::surface::SurfaceOutput::{self, Brightness, Ring};
    let file = settings_file();
    let mut p = Panel::new(&file, "screen:D1:40\n");
    let modules = [("P1", Module::Keypad), ("D1", Module::Dial), ("S6", Module::StreonorS6), ("B1", Module::Base), ("K1", Module::Knob)];
    for _ in 0..2 {
        let open = modules.map(|(serial, _)| p.app.surface.open_for_test(serial));
        let got = |p: &mut Panel| -> Vec<(&str, SurfaceOutput)> {
            p.frame();
            modules
                .iter()
                .zip(&open)
                .flat_map(|((serial, _), rx)| rx.try_iter().map(move |(_, o)| (*serial, o)))
                .filter(|(_, o)| matches!(o, Brightness(_) | Ring(_)))
                .collect()
        };
        let appear = |p: &Panel| {
            for (serial, module) in modules {
                p.events.send(SurfaceEvent::Appeared { serial: serial.to_string(), module, software_ok: true }).unwrap();
            }
        };
        p.app.surface_config.base_ring = None;
        let levels = [("P1", Brightness(100)), ("D1", Brightness(40)), ("S6", Brightness(50))];
        for _ in 0..2 {
            appear(&p);
            assert_eq!(got(&mut p), levels, "found, and put back");
            assert_eq!(got(&mut p), [], "once");
        }
        p.app.surface_config.set_screen_brightness("S6", 80);
        assert_eq!(got(&mut p), [("S6", Brightness(80))], "a change");
        p.app.surface_config.screens.retain(|s| s.0 != "S6");
        assert_eq!(got(&mut p), [("S6", Brightness(50))], "back to its make's");
        for percent in [0, 60, 0, 100] {
            p.app.surface_config.base_ring = Some(percent);
            assert_eq!(got(&mut p), [("B1", Ring(percent))], "out and lit again");
            assert_eq!(got(&mut p), []);
        }
        appear(&p);
        assert_eq!(got(&mut p), [levels.to_vec(), vec![("B1", Ring(100))]].concat());
    }
}

/// An N4 Pro is told whether it vibrates as its line says: when it appears, at a change, again
/// when it is put back, and once; a module without a line, or one that does not vibrate, is told
/// nothing. The buttons in the settings set it and save it, the one chosen lit and neither before
/// a choice. Twice.
#[test]
fn a_panel_gets_its_vibration_whenever_it_appears() {
    use crate::surface::SurfaceOutput::{self, Vibration};
    let file = settings_file();
    let mut p = Panel::new(&file, "vibration:N4:on\nvibration:S6:on\n");
    let modules = [("N4", Module::N4Pro), ("N5", Module::N4Pro), ("S6", Module::StreonorS6)];
    let (on, off) = (rust_i18n::t!("screen_vibration_on").to_string(), rust_i18n::t!("screen_vibration_off").to_string());
    for pass in 0..2 {
        let open = modules.map(|(serial, _)| p.app.surface.open_for_test(serial));
        let got = |p: &mut Panel| -> Vec<(&str, SurfaceOutput)> {
            p.frame();
            modules.iter().zip(&open).flat_map(|((serial, _), rx)| rx.try_iter().map(move |(_, o)| (*serial, o))).filter(|(_, o)| matches!(o, Vibration(_))).collect()
        };
        let appear = |p: &Panel| {
            for (serial, module) in modules {
                p.events.send(SurfaceEvent::Appeared { serial: serial.to_string(), module, software_ok: true }).unwrap();
            }
        };
        p.app.surface_config.vibrations.clear();
        appear(&p);
        assert_eq!(got(&mut p), [], "pass {pass}: without a line, nothing");
        assert!(!lit_in_settings(&mut p, &on) && !lit_in_settings(&mut p, &off), "pass {pass}: neither lit before a choice");
        // From here on the S6 has a line, and is told nothing all the same.
        p.app.surface_config.set_vibration("S6", true);
        p.app.surface_config.set_vibration("N4", true);
        for _ in 0..2 {
            appear(&p);
            assert_eq!(got(&mut p), [("N4", Vibration(true))], "pass {pass}: found, and put back");
            assert_eq!(got(&mut p), [], "pass {pass}: once");
        }
        for (button, want) in [(&off, false), (&on, true), (&off, false)] {
            click_in_settings(&mut p, button);
            assert_eq!(p.app.surface_config.vibration("N4"), Some(want), "pass {pass}: {button} chosen");
            let saved = SurfaceConfig::parse(&std::fs::read_to_string(super::surface_screen::surface_file().unwrap()).unwrap()).0;
            assert_eq!(saved.vibration("N4"), Some(want), "pass {pass}: {button} saved");
            assert_eq!((lit_in_settings(&mut p, &on), lit_in_settings(&mut p, &off)), (want, !want), "pass {pass}: {button} lit, the other not");
            assert_eq!(got(&mut p), [("N4", Vibration(want))], "pass {pass}: {button} sent");
            click_in_settings(&mut p, button);
            assert_eq!(got(&mut p), [], "pass {pass}: {button} again sends nothing");
        }
        p.app.surface_config.set_vibration("N5", true);
        assert_eq!(got(&mut p), [("N5", Vibration(true))], "pass {pass}: a line for the other");
    }
}

/// A screen and the LEDs get only what changed, and all of it anew once their module is put back, of
/// that module only. Twice.
#[test]
fn a_module_gets_what_changed_and_everything_when_it_is_put_back() {
    use crate::surface::SurfaceOutput::{Leds, Screen};
    let file = settings_file();
    let mut p = Panel::new(&file, "masterhub:P1:key0:rx1_audio\nmasterhub:K1:knob0:vfo_a_volume\nmasterhub:D1:dial:drive\n");
    let open = ["P1", "K1", "D1"].map(|serial| p.app.surface.open_for_test(serial));
    // How many screens and LED rows went to the keypad, the knobs and the dial.
    let got = |p: &mut Panel| {
        p.frame();
        [0, 1, 2].map(|n: usize| open[n].try_iter().map(|(_, o)| o).filter(|o| matches!(o, Screen { .. } | Leds(_))).count())
    };
    for pass in 0..2 {
        got(&mut p);
        assert_eq!(got(&mut p), [0, 0, 0], "pass {pass}: nothing changed");
        p.app.rx1_enabled = !p.app.rx1_enabled;
        assert_eq!(got(&mut p)[0], 1, "pass {pass}: its one key");
        for (n, (serial, module, all)) in [("P1", Module::Keypad, 15), ("K1", Module::Knob, 1), ("D1", Module::Dial, 1)].into_iter().enumerate() {
            p.events.send(SurfaceEvent::Appeared { serial: serial.into(), module, software_ok: true }).unwrap();
            let mut want = [0; 3];
            want[n] = all;
            assert_eq!(got(&mut p), want, "pass {pass}: {serial} put back");
            assert_eq!(got(&mut p), [0, 0, 0], "pass {pass}: {serial}, once");
        }
    }
}

/// The VRX keys work on their own VRX as its window does: the frequency of its receiver, the next
/// width of the BW row, and the rows of its spectrum inside their limits; nothing goes out while
/// the server is not connected. Twice.
#[test]
fn the_vrx_keys_are_its_window() {
    let file = settings_file();
    let mut p = Panel::new(&file, "masterhub:P1:key0:vrx1_copy_vfo\nmasterhub:P1:key1:vrx2_copy_vfo\nmasterhub:K1:knob0:vrx2_filter_widen\nmasterhub:K1:knob1:vrx1_ref_level\n");
    for khz in [7_100u64, 14_250] {
        (p.app.frequency_hz, p.app.rx2_frequency_hz) = (khz * 1_000, khz * 1_000 + 500);
        p.press("P1", "key0");
        p.press("P1", "key1");
        assert_eq!(p.sent(), [format!("SetVrxFrequency({})", khz * 1_000), format!("SetVrx2Frequency({})", khz * 1_000 + 500)]);
        assert_eq!((p.app.vrx1_freq_hz, p.app.vrx2_freq_hz), (p.app.frequency_hz, p.app.rx2_frequency_hz));
        p.app.vrx2_mode = 0;
        (p.app.vrx2_filter_low_hz, p.app.vrx2_filter_high_hz) = (0, 2_375);
        p.turn("knob0", 1);
        p.turn("knob0", -1);
        assert_eq!(p.sent(), ["SetVrxFilter(1, 0, 2687)", "SetVrxFilter(1, 0, 2375)"]);
        (p.app.vrx1_ref_db, p.app.vrx1_auto_ref, p.app.vrx2_ref_db, p.app.vrx2_auto_ref) = (-50.0, true, -65.0, true);
        p.turn("knob1", -2);
        assert_eq!((p.app.vrx1_ref_db, p.app.vrx1_auto_ref), (-60.0, false), "turned by hand, so Auto is off");
        assert_eq!((p.app.vrx2_ref_db, p.app.vrx2_auto_ref), (-65.0, true), "the other VRX stays");
    }
    // Without the link, or on a radio without RX2, no key and no MIDI control sets it.
    for (connected, rx2) in [(false, true), (true, false)] {
        (p.app.connected, p.app.rx2_present) = (connected, rx2);
        let was = (p.app.vrx2_freq_hz, p.app.vrx2_filter_high_hz);
        p.press("P1", "key1");
        p.turn("knob0", 1);
        p.app.run_press(RadioFunction::Vrx2CopyVfo, true);
        p.app.run_press(RadioFunction::Vrx2FilterNarrow, true);
        assert_eq!((p.sent(), (p.app.vrx2_freq_hz, p.app.vrx2_filter_high_hz)), (vec![], was));
        p.app.run_press(RadioFunction::Vrx1CopyVfo, true);
        assert_eq!(p.sent().len(), usize::from(connected), "VRX1 rides RX1");
    }
}

/// A slider on the tuner tab sends first what a knob turned and did not send yet.
#[test]
fn a_tuner_slider_sends_the_turned_value_first() {
    use sdr_remote_core::tuner_settings::TunerSetting;
    let file = settings_file();
    let mut p = Panel::new(&file, "masterhub:K1:knob0:tuner_threshold\n");
    for held in [true, false, true] {
        p.app.tuner_edit = None;
        p.turn("knob0", 1);
        p.app.tuner_slid(0, TunerSetting::Hysteresis, 0.7, held);
        let sent = p.sent();
        assert!(sent[0].contains("Threshold") && sent.len() == if held { 1 } else { 2 }, "{sent:?}");
        if !held {
            assert!(sent[1].contains("Hysteresis"), "{sent:?}");
        }
        // The other way round: a turn while the slider is held, and then let go of.
        p.app.tuner_edit = None;
        p.app.tuner_slid(0, TunerSetting::Hysteresis, 0.7, true);
        p.turn("knob0", 1);
        assert_eq!(p.sent(), [""; 0], "both still being set");
        p.app.tuner_slid(0, TunerSetting::Hysteresis, 0.8, false);
        let sent = p.sent();
        assert!(sent.len() == 2 && sent[0].contains("Threshold") && sent[1].contains("Hysteresis") && sent[1].contains("0.8"), "{sent:?}");
    }
}

/// The mode keys of each SDR receiver: LSB, USB and FM set theirs, AM goes AM, SAM, AM, from another
/// mode to AM, and is lit and named for the one that is on, with a picture and without. Nothing
/// goes out without the link, a VRX2 without RX2, or RX1 and RX2 while the mode is locked. Twice,
/// the second time in a new session.
#[test]
fn the_am_key_goes_to_sam_and_back() {
    let file = settings_file();
    let mut p = Panel::new(&file, "");
    let receivers: [(&str, &str, [RadioFunction; 4], fn(&SdrRemoteApp) -> u8, [u8; 5]); 4] = [
        ("RX1", "SetMode(", [RadioFunction::ModeLsb, RadioFunction::ModeUsb, RadioFunction::ModeFm, RadioFunction::ModeAm], |a| a.mode, [0, 1, 5, 6, 10]),
        ("RX2", "SetModeRx2(", [RadioFunction::Rx2ModeLsb, RadioFunction::Rx2ModeUsb, RadioFunction::Rx2ModeFm, RadioFunction::Rx2ModeAm], |a| a.rx2_mode, [0, 1, 5, 6, 10]),
        ("VRX1", "SetVrxMode(", [RadioFunction::Vrx1ModeLsb, RadioFunction::Vrx1ModeUsb, RadioFunction::Vrx1ModeFm, RadioFunction::Vrx1ModeAm], |a| a.vrx1_mode, [1, 0, 4, 2, 3]),
        ("VRX2", "SetVrx2Mode(", [RadioFunction::Vrx2ModeLsb, RadioFunction::Vrx2ModeUsb, RadioFunction::Vrx2ModeFm, RadioFunction::Vrx2ModeAm], |a| a.vrx2_mode, [1, 0, 4, 2, 3]),
    ];
    for generation in [1, 2] {
        p.app.session_generation_seen = generation;
        (p.app.connected, p.app.rx2_present) = (true, true);
        for (name, command, keys, mode, numbers) in receivers {
            let [lsb, usb, fm, am] = keys;
            let presses = [(lsb, 0), (usb, 1), (am, 3), (am, 4), (am, 3), (am, 4), (fm, 2), (am, 3), (usb, 1), (am, 3), (am, 4), (lsb, 0)];
            for (key, at) in presses {
                p.app.run_press(key, true);
                p.app.run_press(key, false);
                let sent = p.sent();
                assert_eq!(sent.iter().filter(|c| **c == format!("{command}{})", numbers[at])).count(), 1, "{name} {key:?}: {sent:?}");
                assert!(sent.iter().all(|c| c.starts_with(command) || c.starts_with("SetVrxFilter(")), "{name} {key:?}: {sent:?}");
                assert_eq!(mode(&p.app), numbers[at], "{name} {key:?}");
                for k in keys {
                    assert_eq!(p.app.is_on(k), Some(k == key), "{name}: {k:?} after {key:?}");
                }
                // With a picture the mode is large, over what it is of.
                p.app.surface_icons.set_for_test(vec![am.config_key().to_string()]);
                let c = p.app.key_content(am);
                assert!(c.icon.is_some() && c.value_first, "{name}");
                assert_eq!((c.title.ends_with("Mode"), c.value.as_str()), (true, if at == 4 { "SAM" } else { "AM" }), "{name} {key:?}");
                p.app.surface_icons.set_for_test(Vec::new());
                let title = p.app.key_content(am).title;
                assert_eq!(title.ends_with("Mode SAM"), at == 4, "{name}: {title}");
                assert_eq!(title.ends_with("Mode AM"), at != 4, "{name}: {title}");
            }
            let was = mode(&p.app);
            for connected in [false, true] {
                // Not connected; then connected while RX2 is not there, or the mode is locked.
                (p.app.connected, p.app.rx2_present, p.app.ptt) = (connected, name != "VRX2", !name.starts_with('V'));
                if connected && name == "VRX1" {
                    continue;
                }
                p.app.run_press(am, true);
                assert_eq!((p.sent(), mode(&p.app)), (vec![], was), "{name}, connected {connected}");
                if name == "VRX2" {
                    p.app.run_press(RadioFunction::Vrx2ModeCycle, true);
                    assert_eq!((p.sent(), mode(&p.app)), (vec![], was), "nor its mode cycle");
                }
            }
            (p.app.connected, p.app.rx2_present, p.app.ptt) = (true, true, false);
        }
        // A VRX keeps the width it has between AM and SAM.
        p.app.run_press(RadioFunction::Vrx1ModeAm, true);
        (p.app.vrx1_filter_low_hz, p.app.vrx1_filter_high_hz) = (-5000, 5000);
        p.sent();
        for mode in [3, 2] {
            p.app.run_press(RadioFunction::Vrx1ModeAm, true);
            assert_eq!(p.sent(), [format!("SetVrxMode({mode})"), "SetVrxFilter(0, -5000, 5000)".to_string()]);
        }
        // A Yaesu has no SAM: AM stays AM.
        for (key, command) in [(RadioFunction::Radio1ModeAm, "SetYaesuMode(6)"), (RadioFunction::Radio2ModeAm, "SetYaesu2Mode(6)")] {
            for _ in 0..3 {
                p.app.run_press(key, true);
                assert_eq!(p.sent(), [command]);
            }
        }
    }
}

/// The mode cycle of RX1 and RX2 has every mode of the mode buttons, and a VRX's numbers are the
/// SDR's both ways.
#[test]
fn the_modes_are_one_list() {
    let sorted = |mut v: Vec<u8>| {
        v.sort();
        v
    };
    let buttons = super::controls::mode::MODES_EXTENDED.iter().map(|m| m.0).collect();
    assert_eq!(sorted(sdr_remote_logic::radio_function::SDR_MODE_CYCLE.to_vec()), sorted(buttons));
    for &(mode, name) in super::helpers::VRX_MODES {
        let sdr = sdr_remote_logic::radio_names::vrx_mode_as_sdr(mode);
        assert_eq!(super::helpers::vrx_mode_number(sdr), Some(mode));
        assert!(super::controls::mode::MODES_EXTENDED.contains(&(sdr, name)), "{name}");
    }
    assert_eq!((sdr_remote_logic::radio_names::vrx_mode_as_sdr(9), super::helpers::vrx_mode_number(7)), (u8::MAX, None));
}

/// No antenna key of the RF2K-S sends while something transmits, each way to know it by itself,
/// and the key is grey then.
#[test]
fn no_rf2k_antenna_key_while_transmitting() {
    let file = settings_file();
    let mut p = Panel::new(&file, "masterhub:P1:key0:rf2k_ant_2\nmasterhub:P1:key1:rf2k_ant_toggle\n");
    type Change = (&'static str, fn(&mut SdrRemoteApp), bool);
    let changes: [Change; 7] = [
        ("receiving", |_| {}, true),
        ("our PTT", |a| a.ptt = true, false),
        ("another station", |a| a.other_tx = true, false),
        ("the radio software", |a| a.radio_transmits = true, false),
        ("30 W through it", |a| a.rf2k_forward_w = 30, false),
        ("29 W", |a| a.rf2k_forward_w = 29, true),
        ("receiving again", |_| {}, true),
    ];
    for _ in 0..2 {
        for (what, change, works) in changes {
            (p.app.ptt, p.app.other_tx, p.app.radio_transmits, p.app.rf2k_forward_w) = (false, false, false, 0);
            change(&mut p.app);
            for key in 0..2u8 {
                assert_eq!(p.screen("P1", key).icon_off, !works, "{what}, key {key}");
                p.press("P1", &format!("key{key}"));
                assert_eq!(p.sent().len(), works as usize, "{what}, key {key}");
            }
        }
    }
}

/// Each window key opens its window and closes it, twice, lit while it is open; not without its
/// radio, and without the server it still closes.
#[test]
fn the_window_keys_open_and_close() {
    let file = settings_file();
    let keys = [
        (RadioFunction::Rx1Window, "EnableSpectrum"),
        (RadioFunction::Rx2Window, "EnableRx2Spectrum"),
        (RadioFunction::Vrx1Window, "SetVrxHighResSpectrum(0"),
        (RadioFunction::Vrx2Window, "SetVrxHighResSpectrum(1"),
        (RadioFunction::Radio1Window, ""),
        (RadioFunction::Radio2Window, ""),
    ];
    let config: String = keys.iter().enumerate().map(|(i, (f, _))| format!("masterhub:P1:key{i}:{}\n", f.config_key())).collect();
    let mut p = Panel::new(&file, &config);
    (p.app.yaesu_present_last, p.app.yaesu2_present_last) = (true, true);
    for (f, _) in keys {
        if p.app.is_on(f) == Some(true) {
            p.app.run_press(f, true);
        }
    }
    p.sent();
    let open = |p: &Panel| keys.map(|(f, _)| p.app.is_on(f).expect("a switch"));
    for pass in 0..2 {
        for (i, (f, command)) in keys.into_iter().enumerate() {
            for on in [true, false] {
                if !on {
                    // The link went: the window can still be closed.
                    p.app.connected = false;
                }
                p.press("P1", &format!("key{i}"));
                let mut want = [false; 6];
                want[i] = on;
                assert_eq!(open(&p), want, "pass {pass}, {f:?} {on}");
                let sent = p.sent();
                assert_eq!(sent.iter().filter(|c| !command.is_empty() && c.starts_with(command) && c.contains(&on.to_string())).count(), !command.is_empty() as usize, "{f:?} {on}: {sent:?}");
                p.app.connected = true;
            }
        }
    }
    // RX1 in the main window is not a window: the key takes it out, and closing ends it.
    (p.app.spectrum_enabled, p.app.spectrum_popout) = (true, false);
    p.press("P1", "key0");
    assert!(p.app.spectrum_popout && p.app.spectrum_enabled);
    // Both receivers in one window: closing one leaves the other.
    p.press("P1", "key1");
    p.app.popout_joined = true;
    p.press("P1", "key0");
    assert_eq!(open(&p), [false, true, false, false, false, false]);
    p.press("P1", "key1");
    // Each radio's window goes by its own radio.
    for there in [0, 1] {
        (p.app.yaesu_popout, p.app.yaesu2_popout) = (true, true);
        (p.app.yaesu_present_last, p.app.yaesu2_present_last) = (there == 0, there == 1);
        assert_eq!(open(&p)[4..], [there == 0, there == 1]);
        let usable = [RadioFunction::Radio1Window, RadioFunction::Radio2Window].map(|f| p.app.available(f));
        assert_eq!(usable, [there == 0, there == 1]);
    }
    (p.app.yaesu_popout, p.app.yaesu2_popout) = (false, false);
    // Without the receiver or the radio there is no window to open.
    p.sent();
    (p.app.thetis_configured, p.app.yaesu_present_last, p.app.yaesu2_present_last) = (false, false, false);
    for i in 0..6 {
        p.press("P1", &format!("key{i}"));
    }
    assert_eq!((open(&p), p.sent()), ([false; 6], Vec::<String>::new()));
}

/// Presses that confirm a choice on the dial do not count as the three that start learning there.
#[test]
fn confirming_three_times_starts_no_learning() {
    let file = settings_file();
    let mut p = Panel::new(&file, ULTRABEAM);
    for n in 0..4 {
        p.input("D1", "dial", InputValue::Relative(1));
        p.press("D1", "dialpress");
        assert_eq!(p.sent().len(), 1, "press {n}");
        assert!(p.app.surface_dial_learn.is_none());
    }
    for _ in 0..3 {
        p.press("D1", "dialpress");
    }
    assert!(p.app.surface_dial_learn.is_some(), "three without a choice still do");
}

/// Presses of a dial that does not show what its press does now count toward no learning: its
/// press sets a mode in the base and nothing in layer M, and until the dial has M on it three
/// presses learn nothing and set no mode; written, three start learning. Twice on one app.
#[test]
fn a_dial_that_does_not_show_its_press_yet_starts_no_learning() {
    let file = settings_file();
    let mut p = Panel::new(&file, "masterhub:D1:dialpress:mode_usb\nlayerkey:P1:key0:M\nready:M\n");
    let open = p.app.surface.open_for_test("D1");
    let written = |p: &mut Panel| {
        p.frame();
        if let Some(n) = open.try_iter().map(|(n, _)| n).max() {
            p.app.surface.set_shown_for_test("D1", n);
        }
    };
    p.events.send(SurfaceEvent::Appeared { serial: "D1".into(), module: Module::Dial, software_ok: true }).unwrap();
    written(&mut p);
    for pass in 0..2 {
        p.press("P1", "key0");
        assert_eq!(p.app.surface_layer_of("D1").as_deref(), Some("M"), "pass {pass}: the layer on");
        p.app.surface_update_outputs();
        p.sent();
        for _ in 0..3 {
            p.press("D1", "dialpress");
        }
        assert!(p.app.surface_dial_learn.is_none(), "pass {pass}: M not on the dial, no learning");
        assert!(p.sent().is_empty(), "pass {pass}: and no mode");
        written(&mut p);
        for _ in 0..3 {
            p.press("D1", "dialpress");
        }
        assert!(p.app.surface_dial_learn.is_some(), "pass {pass}: M on it, three start learning");
        p.app.surface_dial_learn = None;
        p.app.surface_dial_clicks.clear();
        p.press("P1", "key0");
        written(&mut p);
        p.sent();
    }
}

/// A PTT switched on or held on a panel stays on while its layers are walked through, and always
/// stops: switched on, at the next press; held, when its key is let go, in whatever layer and
/// whatever that key is there, which then does nothing else. A layer whose keys are still to be
/// chosen, and the module going, release it. All of it twice.
#[test]
fn a_panel_ptt_stays_on_through_the_layers_and_always_stops() {
    let file = settings_file();
    let layers = "layerkey:P1:key0:menu\nin:menu:layerkey:P1:key1:menu/a\nready:menu\nready:menu/a\nmasterhub:P1:key3:ptt\n\
        in:menu:masterhub:P1:key3:rx1_audio\nin:menu/a:masterhub:P1:key3:ptt\nlayerkey:P1:key5:new\n";
    let on = InputValue::Press(true);
    let off = InputValue::Press(false);
    let mut p = Panel::new(&file, &format!("option:ptt_toggle:1\n{layers}"));
    for pass in 0..2 {
        p.press("P1", "key3");
        assert!(p.app.thetis_latches.surface, "pass {pass}: switched on");
        for key in ["key0", "key1", "key0", "key0"] {
            p.press("P1", key);
            assert!(p.app.thetis_latches.surface, "pass {pass}: {key}");
        }
        let panel = p.app.surface_panel("P1");
        p.app.surface_set_layer(&panel, Some("menu/a".into()), "");
        p.press("P1", "key3");
        assert!(!p.app.thetis_latches.surface, "pass {pass}: the PTT key of another layer switches it off");
        p.app.surface_set_layer(&panel, None, "");
        p.press("P1", "key3");
        p.press("P1", "key5");
        assert!(!p.app.thetis_latches.surface, "pass {pass}: a layer to be set up");
        p.app.surface_set_layer(&panel, None, "");
    }
    let mut p = Panel::new(&file, layers);
    for pass in 0..2 {
        let audio = p.app.rx1_enabled;
        p.input("P1", "key3", on);
        p.sent();
        p.press("P1", "key0");
        assert!(p.app.thetis_latches.surface, "pass {pass}: still held");
        p.input("P1", "key3", off);
        assert!(!p.app.thetis_latches.surface, "pass {pass}: let go in another layer");
        assert_eq!((p.app.rx1_enabled, p.sent()), (audio, Vec::<String>::new()), "pass {pass}: and nothing else");
        // That key does there what it is there, down and up.
        p.press("P1", "key3");
        assert_ne!(p.app.rx1_enabled, audio, "pass {pass}");
        p.press("P1", "key3");
        p.press("P1", "key0");
        // Held, and the module goes while another layer is on; its late release does nothing.
        p.input("P1", "key3", on);
        p.press("P1", "key0");
        p.events.send(SurfaceEvent::Gone { serial: "P1".into() }).unwrap();
        p.frame();
        assert!(!p.app.thetis_latches.surface && p.app.surface_memory.ptt.is_empty(), "pass {pass}: the module gone");
        p.events.send(SurfaceEvent::Appeared { serial: "P1".into(), module: Module::Keypad, software_ok: true }).unwrap();
        p.input("P1", "key3", off);
        assert!(!p.app.thetis_latches.surface && p.app.surface_memory.ptt.is_empty(), "pass {pass}");
        let panel = p.app.surface_panel("P1");
        p.app.surface_set_layer(&panel, None, "");
    }
}

/// The transmitters a panel keys now: the SDR, radio 1, radio 2.
fn panel_keys(p: &Panel) -> [bool; 3] {
    [p.app.thetis_latches.surface, p.app.yaesu_latches[0].surface, p.app.yaesu_latches[1].surface]
}

/// One key is the PTT of another transmitter in another layer: its release lets go of the one it was
/// pressed on, from either side. With the release lost, its next press lets go of that one first.
/// Twice through everything.
#[test]
fn a_release_goes_to_the_transmitter_its_key_was_pressed_on() {
    let file = settings_file();
    let (on, off) = (InputValue::Press(true), InputValue::Press(false));
    let mut p = Panel::new(&file, "layerkey:P1:key0:menu\nready:menu\nmasterhub:P1:key3:ptt\nin:menu:masterhub:P1:key3:yaesu_ptt\n");
    let panel = p.app.surface_panel("P1");
    for pass in 0..2 {
        for (here, there, mine) in [(None, Some("menu"), [true, false, false]), (Some("menu"), None, [false, true, false])] {
            let layer = |l: Option<&str>| l.map(str::to_string);
            p.app.surface_set_layer(&panel, layer(here), "");
            p.input("P1", "key3", on);
            assert_eq!(panel_keys(&p), mine, "pass {pass}, pressed in {here:?}");
            p.app.surface_set_layer(&panel, layer(there), "");
            assert_eq!(panel_keys(&p), mine, "pass {pass}, pressed in {here:?}: still held");
            p.input("P1", "key3", off);
            assert_eq!(panel_keys(&p), [false; 3], "pass {pass}, pressed in {here:?}: let go");
            assert!(p.app.surface_memory.ptt.is_empty());
            // Its release lost: the next press is of the other, and leaves nothing on.
            p.app.surface_set_layer(&panel, layer(here), "");
            p.input("P1", "key3", on);
            p.app.surface_set_layer(&panel, layer(there), "");
            p.input("P1", "key3", on);
            assert_eq!(panel_keys(&p), [mine[1], mine[0], false], "pass {pass}, pressed in {here:?}, release lost: only the other");
            p.input("P1", "key3", off);
            assert_eq!(panel_keys(&p), [false; 3], "pass {pass}, pressed in {here:?}, release lost: all off");
            assert!(p.app.surface_memory.ptt.is_empty());
        }
    }
}

/// A key that was pressed as something else and is a PTT when it is let go: it does not stop what
/// another key holds, on that transmitter or another. With no key holding, such a release lets go as
/// always: nothing stays on.
#[test]
fn a_key_that_became_a_ptt_does_not_stop_what_another_key_holds() {
    let file = settings_file();
    let (on, off) = (InputValue::Press(true), InputValue::Press(false));
    let mut p = Panel::new(
        &file,
        "layerkey:P1:key0:menu\nready:menu\nmasterhub:P1:key3:ptt\nmasterhub:P1:key4:rx1_audio\nmasterhub:P1:key5:rx1_audio\n\
         in:menu:masterhub:P1:key4:ptt\nin:menu:masterhub:P1:key5:yaesu_ptt\n",
    );
    let panel = p.app.surface_panel("P1");
    for pass in 0..2 {
        for key in ["key4", "key5"] {
            p.app.surface_set_layer(&panel, None, "");
            p.input("P1", "key3", on);
            p.input("P1", key, on);
            p.app.surface_set_layer(&panel, Some("menu".into()), "");
            p.input("P1", key, off);
            assert_eq!(panel_keys(&p), [true, false, false], "pass {pass}, {key}: the other key still holds");
            p.input("P1", "key3", off);
            assert_eq!(panel_keys(&p), [false; 3], "pass {pass}, {key}: and lets go itself");
        }
        // No key holds one, and yet it is on.
        p.app.surface_set_layer(&panel, None, "");
        p.input("P1", "key4", on);
        p.app.surface_set_layer(&panel, Some("menu".into()), "");
        p.app.thetis_latches.surface = true;
        p.input("P1", "key4", off);
        assert_eq!(panel_keys(&p), [false; 3], "pass {pass}: let go as always");
        // On toggle no release stops anything: only a press on a PTT of that transmitter does.
        p.app.surface_config.ptt_toggle = true;
        p.app.surface_set_layer(&panel, None, "");
        p.press("P1", "key3");
        p.input("P1", "key4", on);
        p.app.surface_set_layer(&panel, Some("menu".into()), "");
        p.input("P1", "key4", off);
        assert_eq!(panel_keys(&p), [true, false, false], "pass {pass}: switched on stays on");
        p.press("P1", "key4");
        assert_eq!(panel_keys(&p), [false; 3], "pass {pass}: switched off in the other layer");
        p.app.surface_config.ptt_toggle = false;
    }
}

/// The release of a held PTT does nothing else, also where that key is a step or a window in the
/// layer it is let go in; a module that goes switches off what it switched on; and a key held
/// through the loss of the session holds nothing in the next. Twice.
#[test]
fn a_held_ptt_ends_with_its_module_and_with_the_session() {
    let file = settings_file();
    let (on, off) = (InputValue::Press(true), InputValue::Press(false));
    let config = "layerkey:P1:key0:menu\nready:menu\nmasterhub:P1:key3:ptt\nmasterhub:P1:key4:ptt\nin:menu:masterhub:P1:key3:band_up\n";
    let mut p = Panel::new(&file, config);
    let panel = p.app.surface_panel("P1");
    for pass in 0..2 {
        p.input("P1", "key3", on);
        p.app.surface_set_layer(&panel, Some("menu".into()), "");
        p.sent();
        let moved = p.app.surface_memory.moved.len();
        p.input("P1", "key3", off);
        assert_eq!((panel_keys(&p), p.sent(), p.app.surface_memory.moved.len()), ([false; 3], Vec::<String>::new(), moved), "pass {pass}");
        // The session gone with the key still down.
        p.app.surface_set_layer(&panel, None, "");
        p.input("P1", "key3", on);
        p.app.release_all_ptt();
        assert!(panel_keys(&p) == [false; 3] && p.app.surface_memory.ptt.is_empty(), "pass {pass}: the session gone");
        p.input("P1", "key4", on);
        p.input("P1", "key3", off);
        assert_eq!(panel_keys(&p), [true, false, false], "pass {pass}: pressed in the next session, and the late release of the other");
        p.input("P1", "key4", off);
        assert_eq!(panel_keys(&p), [false; 3], "pass {pass}");
    }
    let mut p = Panel::new(&file, &format!("option:ptt_toggle:1\n{config}"));
    for pass in 0..2 {
        p.press("P1", "key3");
        assert_eq!(panel_keys(&p), [true, false, false], "pass {pass}: switched on");
        p.events.send(SurfaceEvent::Gone { serial: "P1".into() }).unwrap();
        p.frame();
        assert_eq!(panel_keys(&p), [false; 3], "pass {pass}: its module gone");
        p.events.send(SurfaceEvent::Appeared { serial: "P1".into(), module: Module::Keypad, software_ok: true }).unwrap();
        p.frame();
    }
}

/// The power of a Tune on a panel: on the dial whose press is the PTT of the SDR and on the Tune key
/// of the SDR, not on a dial of a radio. With its own PTT on the dial shows that. Twice.
#[test]
fn a_panel_shows_the_power_of_a_tune() {
    let file = settings_file();
    for (press, shows) in [("ptt", true), ("yaesu_ptt", false)] {
        let mut p = Panel::new(&file, &format!("masterhub:D1:dial:vfo_a_tune\nmasterhub:D1:dialpress:{press}\nmasterhub:P1:key0:tune_toggle\n"));
        for pass in 0..2 {
            let rest = p.screen("D1", 0);
            assert_eq!(p.screen("P1", 0).value, "", "pass {pass}");
            (p.app.tune_watts, p.app.smeter_tx, p.app.smeter) = (Some(51.6), true, 51.6);
            let dial = p.screen("D1", 0);
            if shows {
                assert_eq!((dial.title.as_str(), dial.value.as_str(), dial.bar), ("Tune", "52 W", Some(0.516)), "pass {pass}");
            } else {
                assert_ne!(dial.title, "Tune", "pass {pass}: the radio does not tune");
            }
            assert_eq!(p.screen("P1", 0).value, "52 W", "pass {pass}");
            (p.app.tune_watts, p.app.smeter_tx, p.app.smeter) = (None, false, -73.0);
            assert_eq!((p.screen("D1", 0).title, p.screen("P1", 0).value), (rest.title, String::new()), "pass {pass}: over");
        }
    }
}

/// The Tune key says why a tune failed: of the tuner the server says the state is of, and never of
/// another, and nothing of it once the server has let the failure go. From a server of before build
/// 83, which does not say, the tuner of the antenna in use, else the first: the fall-back below is
/// for such a server only. Without its board it is not there at all; without a tuner for the
/// antenna it says that; grey while A's antenna has none.
#[test]
fn the_tune_key_says_what_is_wrong() {
    use sdr_remote_core::tuner_settings::TuneFailure;
    let file = settings_file();
    let mut p = Panel::new(&file, "masterhub:P1:key0:tuner_tune\n");
    let first = p.app.tuners_live[0].clone();
    for pass in 0..2 {
        let at = |slot: u8, position: u8, failure| sdr_remote_core::tuner_settings::TunerLive { slot, position: Some(position), failure, ..first.clone() };
        p.app.tuners_live = vec![at(0, 1, Some(TuneFailure::TooLong)), at(1, 2, Some(TuneFailure::NoAnswer))];
        (p.app.amplitec_switch_a, p.app.tuner_state, p.app.tuner_can_tune, p.app.surface_tune_asked_at) = (2, 3, true, None);
        p.frame();
        assert_eq!(p.screen("P1", 0).value, "no answer", "pass {pass}");
        p.app.tuners_live[1].failure = None;
        p.frame();
        assert_eq!(p.screen("P1", 0).value, "X", "pass {pass}: the reason of another is not this one's");
        p.app.amplitec_switch_a = 5;
        assert_eq!(p.screen("P1", 0).value, "too long", "pass {pass}: an older server: no tuner on this antenna, so the first");
        (p.app.tuners_live[0].failure, p.app.tuners_live[1].failure) = (None, Some(TuneFailure::NoAnswer));
        assert_eq!(p.screen("P1", 0).value, "X", "pass {pass}: the first said none, and the other is not in use");
        (p.app.tuners_live[0].failure, p.app.tuners_live[1].failure) = (Some(TuneFailure::TooLong), None);
        p.app.amplitec_switch_a = 0;
        assert_eq!(p.screen("P1", 0).value, "too long", "pass {pass}: no Amplitec");
        // A server that says whose state it is: that one, whatever antenna it is heard to be on.
        p.app.amplitec_switch_a = 1;
        (p.app.tuners_live[1].in_use, p.app.tuners_live[1].failure) = (true, Some(TuneFailure::NoAnswer));
        assert_eq!(p.screen("P1", 0).value, "no answer", "pass {pass}: as the server says");
        p.app.tuners_live[1].failure = None;
        assert_eq!(p.screen("P1", 0).value, "X", "pass {pass}: it said no reason");
        p.app.tuners_live[1].in_use = false;
        // The server chooses the same way, in one function for the state it sends and for the press.
        let server = sdr_remote_core::source_text::production_code(&include_str!("../../../sdr-remote-server/src/network.rs").replace("\r\n", "\n"));
        let arm = sdr_remote_core::source_text::production_code(&include_str!("../../../sdr-remote-server/src/amplitec_b.rs").replace("\r\n", "\n"));
        assert_eq!(arm.matches("    match switch_a.and_then(antenna) {\n        Some(p) => tuners.for_amplitec_pos(p),\n        None => tuners.primary(),\n    }").count(), 1, "the tuner of the antenna; the first only without the Amplitec's position");
        // Shown without one on A's antenna: the first one's state, and `can_tune` false.
        assert_eq!(server.matches("a_tuner.clone().or_else(|| tuners.primary())").count(), 1);
        assert_eq!(server.matches("crate::amplitec_b::tuner_for_a_tune(").count(), 2, "for the state and for the press");
        // As the server says it without the board: the tuner is away as well.
        p.app.amplitec_switch_a = 2;
        (p.app.tuners_live[1].failure, p.app.tuner_connected) = (Some(TuneFailure::NoBoard), false);
        let gone = p.screen("P1", 0);
        assert_eq!((gone.title, gone.value), (rust_i18n::t!("screen_not_available").to_string(), String::new()), "pass {pass}");
        (p.app.tuners_live[1].failure, p.app.tuner_connected) = (None, true);
        p.app.tuner_state = 0;
        p.frame();
        assert_eq!(p.screen("P1", 0).value, "", "pass {pass}");
        p.app.tuner_can_tune = false;
        p.frame();
        assert_eq!(p.screen("P1", 0).value, "no tuner", "pass {pass}");
        p.sent();
        p.press("P1", "key0");
        assert_eq!(p.sent(), Vec::<String>::new(), "pass {pass}: and asks for nothing");
    }
}

/// Removing a layer takes what is under it along, puts a panel that was in it a layer up with its
/// PTT released, and leaves the other layers as they were.
#[test]
fn a_removed_layer_is_gone_with_what_is_under_it() {
    let file = settings_file();
    let config = "layerkey:P1:key0:menu\nin:menu:layerkey:P1:key1:menu/a\nin:menu/a:layerkey:P1:key2:menu/a/b\nin:menu/a/b:masterhub:P1:key3:ptt\n\
        in:menu/a:empty:P1:key9\nready:menu\nready:menu/a\nready:menu/a/b\n";
    let mut p = Panel::new(&file, config);
    let panel = p.app.surface_panel("P1");
    for key in ["key0", "key1", "key2"] {
        p.press("P1", key);
    }
    assert_eq!(p.app.surface_layer_of_panel(&panel).as_deref(), Some("menu/a/b"));
    p.input("P1", "key3", InputValue::Press(true));
    assert!(p.app.thetis_latches.surface);
    let typed = p.app.surface_config.mappings.iter().find(|m| m.layer.as_deref() == Some("menu/a/b")).expect("the PTT");
    p.app.surface_inverse_edit = Some(super::surface_screen::InverseEdit::of(typed));
    // Not while a key is being learned, which may be going into it.
    let before = p.app.surface_config.to_text();
    p.app.surface_learning = true;
    p.app.surface_remove("menu/a");
    assert_eq!(p.app.surface_config.to_text(), before);
    assert!(p.app.thetis_latches.surface);
    p.app.surface_learning = false;
    for pass in 0..2 {
        p.app.surface_remove("menu/a");
        assert!(!p.app.thetis_latches.surface);
        assert!(p.app.surface_inverse_edit.is_none(), "the text typed for a control in it");
        assert_eq!(p.app.surface_layer_of_panel(&panel).as_deref(), Some("menu"), "pass {pass}");
        assert_eq!(p.app.surface_config.layers(), ["menu"], "pass {pass}");
    }
    // With nothing to remove a PTT goes on.
    p.app.thetis_latches.surface = true;
    p.app.surface_remove("menu/a");
    assert!(std::mem::take(&mut p.app.thetis_latches.surface));
    // A layer no panel is in: its keys change, so a PTT held on a panel goes as well.
    p.app.surface_config = SurfaceConfig::parse("layerkey:P1:key0:menu\nin:menu:layerkey:P1:key1:menu/a\nready:menu\nready:menu/a\n").0;
    p.app.surface_set_layer(&panel, Some("menu".to_string()), "");
    p.app.thetis_latches.surface = true;
    p.app.surface_remove("menu/a");
    assert!(!p.app.thetis_latches.surface);
    // One whose keys are still being chosen goes as well.
    p.app.surface_config.reset_layer("menu", &|_| true);
    p.app.surface_remove("menu");
    assert_eq!((p.app.surface_layer_of_panel(&panel), p.app.surface_config.to_text()), (None, SurfaceConfig::default().to_text()));
}

/// A next session within one frame: what the screens still show is the last session's, so a press
/// on them confirms nothing, also not the same frequency chosen again before it was shown, and the
/// key does not do its own function (motors) either.
#[test]
fn a_press_in_the_frame_of_a_new_session_moves_nothing() {
    use sdr_remote_logic::state::RadioState;
    let file = settings_file();
    let mut p = Panel::new(&file, ULTRABEAM);
    // What a press does in the frame of a change, before the panels show it.
    p.shows_first = false;
    let (tx, rx) = tokio::sync::watch::channel(RadioState::default());
    p.app.state_rx = rx;
    let mut there = RadioState::default();
    (there.connected, there.ub_connected, there.ub_frequency_khz) = (true, true, 14_200);
    let press = InputValue::Press(true);
    for pass in 0..2 {
        for (knob, serial, key) in [("knob1", "P1", "key1"), ("knob0", "P1", "key0"), ("knob0", "P1", "key2"), ("knob1", "D1", "dialpress")] {
            for again in [false, true] {
                tx.send(there.clone()).unwrap();
                p.app.sync_state();
                p.turn(knob, 1);
                p.sent();
                there.session_generation += 1;
                tx.send(there.clone()).unwrap();
                p.app.sync_state();
                p.sent();
                let both = [("K1", knob, InputValue::Relative(1)), (serial, key, press)];
                p.at_once(&both[!again as usize..]);
                assert_eq!(p.sent(), Vec::<String>::new(), "pass {pass}, {key}, chosen again {again}");
                p.app.ub_chosen = None;
                p.app.surface_dial_clicks.clear();
                p.frame();
            }
        }
    }
}

/// On a dial whose press shows its inverse (MUTE) a choice goes before that, and the press confirms
/// it, also in the dark half of its blinking; after it the dial says MUTE again.
#[test]
fn a_choice_on_a_muted_dial_is_seen_and_confirmed() {
    let file = settings_file();
    let mut p = Panel::new(&file, "masterhub:D1:dial:ultrabeam_band\nmasterhub:D1:dialpress:rx1_audio\ninverse:D1:dialpress:MUTE\n");
    p.app.rx1_enabled = false;
    let half = Duration::from_millis(super::surface_screen::BLINK_HALF_MS as u64);
    // The last two after the dial stood still long enough to show its own look again.
    let rest = half * 12;
    for ago in [Duration::ZERO, half + half / 4, half * 2 + half / 4, half + half / 4, rest + half / 4, rest + half + half / 4] {
        p.app.ub_frequency_khz = 14_200;
        assert_eq!(p.screen("D1", 0).value, "MUTE");
        p.input("D1", "dial", InputValue::Relative(1));
        p.chosen_ago(ago);
        for at in p.app.surface_memory.moved.values_mut() {
            *at = Instant::now().checked_sub(ago).unwrap();
        }
        let dark = ago.as_millis() / half.as_millis() % 2 == 1;
        assert_eq!(p.screen("D1", 0).value, if dark { "" } else { "17m" }, "{ago:?}");
        p.press("D1", "dialpress");
        assert_eq!(p.sent(), ["UbSetFrequency(18118, 1)"], "{ago:?}");
        assert!(!p.app.rx1_enabled, "the audio stays as it was");
    }
}

/// A radio's window closed and opened again before a frame saw it closed lets go of the PTT
/// pressed in it, and only of that: not of the other radio's, nor of one from a key or MIDI.
#[test]
fn closing_a_radio_window_lets_go_of_its_ptt() {
    let file = settings_file();
    let mut p = Panel::new(&file, "masterhub:P1:key0:radio1_window\nmasterhub:P1:key1:radio2_window\n");
    (p.app.yaesu_present_last, p.app.yaesu2_present_last) = (true, true);
    (p.app.yaesu_popout, p.app.yaesu2_popout) = (true, true);
    let press = InputValue::Press(true);
    p.app.multi_tx = true;
    p.app.save_ptt_config();
    for (midi, space) in [(true, false), (false, false), (true, true), (false, true), (true, false), (false, true)] {
        for slot in 0..2usize {
            let key = format!("key{slot}");
            p.app.yaesu_latches = Default::default();
            for latches in &mut p.app.yaesu_latches {
                (latches.mouse, latches.space, latches.midi) = (!space, space, midi);
            }
            p.app.drive_ptt();
            assert_eq!(p.app.yaesu_ptt_last_sent, [true; 2], "both transmit");
            p.sent();
            p.at_once(&[("P1", &key, press), ("P1", &key, press)]);
            assert!(p.app.yaesu_popout && p.app.yaesu2_popout, "open again");
            let left = p.app.yaesu_latches[slot];
            assert!(!left.mouse && !left.space && left.midi == midi, "radio {slot}");
            p.app.drive_ptt();
            let mut on = [true; 2];
            on[slot] = midi;
            assert_eq!(p.app.yaesu_ptt_last_sent, on, "only the radio of that window, and not for MIDI");
            let sent: Vec<String> = p.sent().into_iter().filter(|c| c.contains("Ptt")).collect();
            let off = ["SetYaesuPtt(false)", "SetYaesu2Ptt(false)"][slot];
            assert_eq!(sent, if midi { vec![] } else { vec![off] });
            p.app.yaesu_latches = Default::default();
            p.app.drive_ptt();
            assert_eq!(p.app.yaesu_ptt_last_sent, [false; 2]);
        }
    }
}

/// From one transmitter to another in one frame, every pair both ways: the first goes off before the
/// second goes on, and the speaker stays muted for the second when it is muted at all. With several
/// transmitters allowed at once and not.
#[test]
fn the_transmitter_that_stops_goes_off_before_the_next_goes_on() {
    let file = settings_file();
    let mut p = Panel::new(&file, "masterhub:P1:key0:ptt\n");
    p.app.thetis_ptt_allowed = true;
    fn hold(p: &mut Panel, target: u8, on: bool) {
        p.app.tx_latches(target).0.midi = on;
    }
    const SAYS: [&str; 3] = ["SetPtt", "SetYaesuPtt", "SetYaesu2Ptt"];
    for (multi, spike) in [(false, true), (false, false), (true, true), (true, false)] {
        (p.app.multi_tx, p.app.spike_protection) = (multi, spike);
        for (from, to) in [(0u8, 1u8), (1, 0), (0, 2), (2, 0), (1, 2), (2, 1)] {
            hold(&mut p, from, true);
            p.app.drive_ptt();
            p.sent();
            hold(&mut p, from, false);
            hold(&mut p, to, true);
            p.app.drive_ptt();
            let sent = p.sent();
            let ptt: Vec<&String> = sent.iter().filter(|c| SAYS.iter().any(|s| c.starts_with(&format!("{s}(")))).collect();
            assert_eq!(ptt, [&format!("{}(false)", SAYS[from as usize]), &format!("{}(true)", SAYS[to as usize])], "{from} to {to}, {multi} {spike}");
            assert_eq!(sent.iter().filter(|c| c.starts_with("SetPlaybackMute")).count(), 0, "{from} to {to}, {multi} {spike}: it stays as it was");
            hold(&mut p, to, false);
            p.app.drive_ptt();
            p.sent();
        }
    }
}

/// The speaker is muted from the first transmitter that goes on until the last that goes off, before
/// the PTT it belongs to, and only with spike protection; also when that is switched off meanwhile,
/// and when the link goes. Every two of the three, twice.
#[test]
fn the_speaker_is_muted_until_the_last_transmitter_stops() {
    let file = settings_file();
    let mut p = Panel::new(&file, "masterhub:P1:key0:ptt\n");
    p.app.thetis_ptt_allowed = true;
    p.app.multi_tx = true;
    fn hold(p: &mut Panel, target: u8, on: bool) -> Vec<String> {
        p.hold_ptt(target, on);
        p.sent().into_iter().filter(|c| c.contains("Mute") || c.contains("Ptt(")).map(|c| c.replace("SetPlaybackMute", "Mute")).collect()
    }
    const SAYS: [&str; 3] = ["SetPtt", "SetYaesuPtt", "SetYaesu2Ptt"];
    for _ in 0..2 {
        for spike in [true, false] {
            for (a, b) in [(0u8, 1u8), (1, 0), (0, 2), (2, 0), (1, 2), (2, 1)] {
                p.app.spike_protection = spike;
                let with = |mute: &str, ptt: String| if spike { vec![mute.to_string(), ptt] } else { vec![ptt] };
                let (on, off) = (|t: u8| format!("{}(true)", SAYS[t as usize]), |t: u8| format!("{}(false)", SAYS[t as usize]));
                assert_eq!(hold(&mut p, a, true), with("Mute(true)", on(a)), "{a} {b}");
                assert_eq!(hold(&mut p, b, true), [on(b)], "{a} {b}: muted already");
                assert_eq!(hold(&mut p, a, false), [off(a)], "{a} {b}: {b} still transmits");
                assert_eq!(hold(&mut p, b, false), with("Mute(false)", off(b)), "{a} {b}: the last");
                hold(&mut p, a, true);
                p.app.spike_protection = false;
                p.app.drive_ptt();
                assert_eq!(p.sent(), if spike { vec!["SetPlaybackMute(false)".to_string()] } else { vec![] }, "{a}: switched off meanwhile");
                p.app.spike_protection = spike;
                p.app.drive_ptt();
                p.sent();
                p.app.release_all_ptt();
                let mutes: Vec<String> = p.sent().into_iter().filter(|c| c.contains("Mute")).collect();
                assert_eq!(mutes, if spike { vec!["SetPlaybackMute(false)".to_string()] } else { vec![] }, "{a}: the link gone");
                p.app.drive_ptt();
                assert_eq!(p.sent().iter().filter(|c| c.contains("Mute")).count(), 0, "{a}: once");
            }
        }
    }
}

/// The dial of RX1 and of RX2 with the PTT of the SDR under its press, from the radio's word on: the
/// power during the over, through the end of it and until the first S reading of its own receiver,
/// never the frequency in between. Without any reading it goes back to the frequency. Twice.
#[test]
fn the_dial_never_shows_the_frequency_between_the_power_and_the_s_reading() {
    use sdr_remote_logic::state::RadioState;
    let file = settings_file();
    for rx2 in [false, true] {
        let turn = if rx2 { "vfo_b_tune" } else { "vfo_a_tune" };
        let mut p = Panel::new(&file, &format!("masterhub:D1:dial:{turn}\nmasterhub:D1:dialpress:ptt\n"));
        let mut there = RadioState::default();
        let mut now = Instant::now();
        // What the engine's tick makes of it, as the client takes it over.
        let mut shows = |p: &mut Panel, ptt: bool, server: bool, reading: f32, ms: u64| {
            now += Duration::from_millis(ms);
            there.smeter = if rx2 && !(ptt || server) { -80.0 } else { reading };
            there.step_meter(ptt || server, now);
            p.app.ptt = ptt;
            (p.app.smeter, p.app.rx2_smeter) = (there.smeter, if rx2 { reading } else { -80.0 });
            (p.app.smeter_tx, p.app.smeter_after_tx) = (there.smeter_tx, there.tune_meter.after_watts());
            p.screen("D1", 0).value
        };
        let s = sdr_remote_core::s_meter::text(-85.0);
        for pass in 0..2 {
            assert_eq!(shows(&mut p, false, false, -85.0, 5_000), s, "{turn} {pass}");
            assert_eq!(shows(&mut p, true, false, 13.0, 10), "13 W", "{turn} {pass}");
            assert_eq!(shows(&mut p, false, true, 12.0, 10), "12 W", "{turn} {pass}: released, it finishes");
            assert_eq!(shows(&mut p, false, false, -200.0, 10), "0 W", "{turn} {pass}: over, no reading yet");
            assert_eq!(shows(&mut p, false, false, -200.0, 300), "0 W", "{turn} {pass}");
            assert_eq!(shows(&mut p, false, false, -85.0, 10), s, "{turn} {pass}: the reading");
            shows(&mut p, true, false, 13.0, 10);
            assert!(shows(&mut p, false, false, -200.0, 2_000).contains('.'), "{turn} {pass}: none came, the frequency");
        }
    }
}

/// The client takes over from the engine that its meter was in watts until a moment ago. Twice.
#[test]
fn the_moment_after_a_transmission_comes_from_the_engine() {
    use sdr_remote_logic::state::RadioState;
    let file = settings_file();
    let mut p = Panel::new(&file, "masterhub:D1:dial:vfo_a_tune\n");
    let (tx, rx) = tokio::sync::watch::channel(RadioState::default());
    p.app.state_rx = rx;
    let mut there = RadioState::default();
    let start = Instant::now();
    for pass in 0..2u64 {
        for (ptt, ms, want) in [(true, 0, (true, false)), (false, 10, (false, true)), (false, 5_000, (false, false))] {
            there.step_meter(ptt, start + Duration::from_millis(pass * 10_000 + ms));
            tx.send(there.clone()).unwrap();
            p.app.sync_state();
            assert_eq!((p.app.smeter_tx, p.app.smeter_after_tx), want, "pass {pass}: {ms} ms");
        }
    }
}

/// On the desktop: the level key of the radio that transmits is this client's microphone on its way
/// there, as a PTT puts it on, and the receiver again once it is let go. Every transmitter, twice.
#[test]
fn the_level_key_of_the_radio_that_transmits_is_the_microphone() {
    let file = settings_file();
    let mut p = Panel::new(&file, "masterhub:P1:key0:rx1_level\nmasterhub:P1:key1:radio1_level\nmasterhub:P1:key2:radio2_level\n");
    p.app.thetis_ptt_allowed = true;
    (p.app.rx1_enabled, p.app.yaesu_enabled, p.app.yaesu2_enabled) = (true, true, true);
    (p.app.playback_level, p.app.playback_level_yaesu, p.app.playback_level_yaesu2) = (0.1, 0.2, 0.3);
    (p.app.capture_level, p.app.yaesu_mic_levels) = (0.7, [0.6, 0.5]);
    p.app.surface_levels.clear();
    let text = super::audio_levels::level_text;
    let values = |p: &mut Panel| [0u8, 1, 2].map(|k| p.screen("P1", k).value);
    let rest = [text(0.1), text(0.2), text(0.3)];
    for pass in 0..2 {
        for (target, mic) in [(0u8, 0.7), (1, 0.6), (2, 0.5)] {
            assert_eq!(values(&mut p), rest, "pass {pass}");
            p.hold_ptt(target, true);
            let mut want = rest.clone();
            want[target as usize] = text(mic);
            assert_eq!(values(&mut p), want, "pass {pass}: {target}");
            // Softer a moment later: the number holds the loudest, as of a receiver.
            (p.app.capture_level, p.app.yaesu_mic_levels) = (0.01, [0.01; 2]);
            assert_eq!(values(&mut p), want, "pass {pass}: {target}");
            (p.app.capture_level, p.app.yaesu_mic_levels) = (0.7, [0.6, 0.5]);
            p.hold_ptt(target, false);
        }
    }
    assert_eq!(p.app.audio_level(RadioFunction::Rx1Level), Some(0.1));
}

/// Straight from one radio to the other: the key of the second starts with its own microphone, none
/// until a frame of it was measured, and not with the loudest of the first. Twice, both ways.
#[test]
fn the_level_key_of_the_next_radio_does_not_start_with_the_last_ones_microphone() {
    let file = settings_file();
    let mut p = Panel::new(&file, "masterhub:P1:key0:radio1_level\nmasterhub:P1:key1:radio2_level\n");
    (p.app.yaesu_enabled, p.app.yaesu2_enabled) = (true, true);
    let text = super::audio_levels::level_text;
    p.app.yaesu_mic_levels = [0.9, 0.0];
    p.hold_ptt(1, true);
    assert_eq!(p.screen("P1", 0).value, text(0.9));
    for pass in 0..2 {
        for (from, to) in [(1u8, 2u8), (2, 1)] {
            p.latch(from, false);
            p.hold_ptt(to, true);
            let key = to - 1;
            assert_eq!(p.screen("P1", key).value, text(0.0), "pass {pass}: no frame yet");
            p.app.yaesu_mic_levels = [0.0; 2];
            p.app.yaesu_mic_levels[key as usize] = 0.9;
            p.app.surface_levels.clear();
            assert_eq!(p.screen("P1", key).value, text(0.9), "pass {pass}");
        }
    }
}

/// The microphone of the server tab and of its panel key is that of our own transmission: another
/// station on a radio, or the button on the radio itself, changes nothing.
#[test]
fn the_microphone_level_is_of_our_own_transmission() {
    let file = settings_file();
    let mut p = Panel::new(&file, "masterhub:P1:key0:mic_level\n");
    p.app.thetis_ptt_allowed = true;
    (p.app.capture_level, p.app.yaesu_mic_level) = (0.7, 0.2);
    for pass in 0..2 {
        (p.app.yaesu_tx_active, p.app.yaesu2_tx_active) = (true, true);
        p.hold_ptt(0, true);
        assert_eq!(p.app.mic_level_now().1, 0.7, "pass {pass}: on the SDR, someone else on a radio");
        p.hold_ptt(0, false);
        (p.app.yaesu_tx_active, p.app.yaesu2_tx_active) = (false, false);
        for target in [1, 2] {
            p.hold_ptt(target, true);
            assert_eq!(p.app.mic_level_now(), ("Yaesu Mic:".to_string(), 0.2), "pass {pass}: {target}, the radio has not said it yet");
            p.hold_ptt(target, false);
        }
    }
}

/// The client with a wizard that opens and closes, the space bar, and the mouse button on the PTT of
/// one transmitter or beside it: one whole frame, and the PTT commands of it.
struct Desk {
    p: Panel,
    now: Instant,
}

impl Desk {
    fn new(file: &SettingsFile) -> Self {
        let config = "masterhub:P1:key0:ptt\nmasterhub:P1:key1:yaesu_ptt\nmasterhub:P1:key2:radio2_ptt\nmasterhub:P1:key3:tune_toggle\nmasterhub:P1:key4:rx1_audio\nmasterhub:K1:knob0:vfo_a_volume\n";
        let mut p = Panel::new(file, config);
        (p.app.thetis_ptt_allowed, p.app.spike_protection) = (true, true);
        (p.app.yaesu_popout, p.app.yaesu2_popout) = (true, true);
        Desk { p, now: Instant::now() }
    }

    fn wizard(&mut self, open: bool) {
        self.p.app.wizard_state = open.then(|| super::wizard::WizardState::new(String::new(), String::new()));
    }

    fn others_transmit(&mut self, by_other: bool) {
        let app = &mut self.p.app;
        (app.other_tx, app.yaesu_held_by_other, app.yaesu2_held_by_other) = (by_other, by_other, by_other);
    }

    /// One frame of 50 ms with the keys of transmitter `t` as they are: `mouse` is the button and
    /// whether the pointer is on the PTT.
    fn frame(&mut self, t: u8, space: bool, mouse: Option<bool>) -> Vec<String> {
        self.now += Duration::from_millis(50);
        if self.p.app.wizard_state.is_none() {
            let (latches, resampled) = self.p.app.tx_latches(t);
            if resampled.contains(&PttSource::Mouse) {
                *latches = latches.hold(PttSource::Mouse, mouse == Some(true), resampled);
            }
            *latches = latches.hold(PttSource::Space, space, resampled);
        }
        self.p.app.frame_ptt_with(space || mouse.is_some(), self.now);
        self.ptt()
    }

    fn frames(&mut self, n: usize, t: u8, space: bool, mouse: Option<bool>) -> Vec<String> {
        (0..n).flat_map(|_| self.frame(t, space, mouse)).collect()
    }

    /// Everything let go, long enough for a PTT to be free again.
    fn rest(&mut self, t: u8) {
        self.others_transmit(false);
        self.frames(30, t, false, None);
        self.p.sent();
    }

    fn ptt(&mut self) -> Vec<String> {
        self.p.sent().into_iter().filter(|c| c.contains("Ptt(") || c.contains("Mute")).collect()
    }
}

const SAYS: [&str; 3] = ["SetPtt", "SetYaesuPtt", "SetYaesu2Ptt"];

/// Switched on with a key, a click, the space bar or the mouse: the wizard that opens puts it off,
/// and the speaker back on. A press under it puts none on, nor does its release. Every transmitter,
/// twice.
#[test]
fn no_ptt_is_on_under_the_wizard() {
    let file = settings_file();
    let mut d = Desk::new(&file);
    for (pass, t) in (0..2).flat_map(|n| [0u8, 1, 2].into_iter().map(move |t| (n, t))) {
        let (on, off) = (format!("{}(true)", SAYS[t as usize]), format!("{}(false)", SAYS[t as usize]));
        let key = format!("key{t}");
        for refused in [false, true] {
            d.p.input("P1", &key, InputValue::Press(true));
            assert_eq!(d.frame(t, false, None), ["SetPlaybackMute(true)".to_string(), on.clone()], "pass {pass}");
            if refused {
                d.p.app.release_tx_latch(t as usize, super::sync_state::PttRelease::Refused, false);
            }
            d.wizard(true);
            assert_eq!(d.frame(t, false, None), ["SetPlaybackMute(false)".to_string(), off.clone()], "pass {pass}: it opens");
            for down in [false, true] {
                d.p.input("P1", &key, InputValue::Press(down));
                assert_eq!(d.frame(t, true, Some(true)), Vec::<String>::new(), "pass {pass}: under it");
            }
            // Closed with the key of the panel still down: that press is over.
            d.wizard(false);
            assert_eq!(d.frames(30, t, false, None), Vec::<String>::new(), "pass {pass}: after it");
            d.p.input("P1", &key, InputValue::Press(false));
            assert_eq!(d.frame(t, false, None), Vec::<String>::new(), "pass {pass}");
        }
        // Switched on with a click: off, and after it the button is free.
        (d.p.app.ptt_toggle_mode, d.p.app.yaesu_ptt_toggle_mode, d.p.app.yaesu2_ptt_toggle_mode) = (true, true, true);
        for _ in 0..2 {
            let (latches, resampled) = d.p.app.tx_latches(t);
            *latches = latches.latching_press(PttSource::Mouse, resampled);
            assert_eq!(d.frame(t, false, None).len(), 2, "pass {pass}: {t} a click");
            d.wizard(true);
            assert_eq!(d.frame(t, false, Some(true)).len(), 2, "pass {pass}: {t} off");
            d.wizard(false);
            d.rest(t);
        }
        (d.p.app.ptt_toggle_mode, d.p.app.yaesu_ptt_toggle_mode, d.p.app.yaesu2_ptt_toggle_mode) = (false, false, false);
    }
}

/// The space bar or the mouse button still down when the wizard closes puts no PTT on before it came
/// up, however it got there: pressed before the wizard or in it, the transmitter busy for some
/// frames after it, the pointer beside the button and then on it, a window closed or the keyboard
/// taken by another window for a moment. Up and down again it transmits. Every transmitter, twice.
#[test]
fn what_was_held_under_the_wizard_comes_up_before_a_ptt() {
    let file = settings_file();
    let mut d = Desk::new(&file);
    let none = Vec::<String>::new();
    for (pass, t) in (0..2).flat_map(|n| [0u8, 1, 2].into_iter().map(move |t| (n, t))) {
        for (space, mouse, before, busy) in [true, false].into_iter().flat_map(|s| {
            [(true, false), (true, true), (false, false), (false, true)].map(|(before, busy)| (s, (!s).then_some(true), before, busy))
        }) {
            let why = format!("pass {pass}: {t} space {space} before {before} busy {busy}");
            assert_eq!(d.frame(t, space && before, mouse.filter(|_| before)).len(), if before { 2 } else { 0 }, "{why}");
            d.wizard(true);
            assert_eq!(d.frame(t, space, mouse).len(), if before { 2 } else { 0 }, "{why}: off");
            d.others_transmit(busy);
            assert_eq!(d.frames(3, t, space, mouse), none, "{why}: under it");
            d.wizard(false);
            assert_eq!(d.frames(3, t, space, mouse), none, "{why}: it closed, the transmitter as it was");
            d.others_transmit(false);
            assert_eq!(d.frames(30, t, space, mouse), none, "{why}: free, and the key never let go");
            if !space {
                // Beside the button, and on it again, without the button of the mouse coming up.
                assert_eq!(d.frames(30, t, false, Some(false)), none, "{why}: beside it");
                assert_eq!(d.frames(30, t, false, Some(true)), none, "{why}: and on it");
            }
            let latches = d.p.app.tx_latches(t).0;
            *latches = sdr_remote_logic::ptt_intent::Latches::window_gone(*latches);
            assert_eq!(d.frames(3, t, space, mouse), none, "{why}: its window closed and opened");
            // Another window takes the keyboard: up, and down again with the next repeat.
            assert_eq!(d.frames(21, t, false, None), none, "{why}: not heard for a moment");
            assert_eq!(d.frames(30, t, space, mouse), none, "{why}: and there again");
            // Up for real, and a new press.
            assert_eq!(d.frames(25, t, false, None), none, "{why}: up");
            assert_eq!(d.frame(t, space, mouse).len(), 2, "{why}: a new press");
            assert_eq!(d.frame(t, false, None).len(), 2, "{why}: and its release");
            d.rest(t);
        }
        // Let go under the wizard: nothing waits for a key, only for the moment after it.
        d.wizard(true);
        d.frames(3, t, true, None);
        d.frame(t, false, None);
        d.wizard(false);
        d.rest(t);
        assert_eq!(d.frame(t, true, None).len(), 2, "pass {pass}: {t} let go under it");
        d.rest(t);
    }
    // Each frame ends in `frame_ptt`, the wizard's and the others (after the radios' windows), and it
    // reads the windows of the radios too.
    let update = include_str!("update.rs").replace("\r\n", "\n");
    assert_eq!(update.matches("        if self.wizard_state.is_some() {\n            self.frame_ptt(ctx);\n").count(), 1);
    assert_eq!(update.matches("self.frame_ptt(ctx);").count(), 1);
    assert_eq!(update.matches("        self.render_yaesu_popouts(ctx);\n        self.frame_ptt(ctx)\n").count(), 1);
    assert_eq!(update.matches("self.radio_windows_and_ptt(ctx);").count(), 1);
    assert_eq!(update.matches("self.frame_ptt_with(held, Instant::now());").count(), 1);
    assert_eq!(update.matches("self.drive_ptt();").count(), 1, "the decision only from there");
}

/// A Tune that waits for the PA and ripens in exactly the frame the wizard opens does not go out:
/// the waits run in `frame_ptt_with`, after the stop. Without the wizard it does go out there. Twice.
#[test]
fn a_waiting_tune_does_not_start_in_the_frame_the_wizard_opens() {
    use sdr_remote_logic::tune_button::{Pa, Server, PA_STANDBY_WAIT};
    let file = settings_file();
    let mut d = Desk::new(&file);
    let (server, rx) = tokio::sync::watch::channel(sdr_remote_logic::state::RadioState::default());
    server.send_modify(|s| {
        (s.connected, s.power_on, s.thetis_tune_known, s.thetis_tune) = (true, true, true, false);
        (s.rf2k_available, s.rf2k_connected, s.rf2k_operate) = (true, true, true);
    });
    d.p.app.state_rx = rx;
    let (on, off) = (format!("{:?}", Command::ThetisTune(true)), format!("{:?}", Command::ThetisTune(false)));
    for pass in 0..2 {
        for wizard in [true, false] {
            let why = format!("pass {pass} wizard {wizard}");
            let s = server.borrow().clone();
            let acts = d.p.app.thetis_tune_button.press(d.now, Server::of(&s), Pa::of(&s));
            assert!(d.p.app.thetis_tune_button.waiting(), "{why}: {acts:?}");
            d.p.sent();
            d.now += PA_STANDBY_WAIT + Duration::from_millis(10);
            d.wizard(wizard);
            for frame in 0..2 {
                d.p.app.frame_ptt_with(false, d.now);
                let tunes = d.p.sent().into_iter().filter(|c| *c == on || *c == off).collect::<Vec<_>>();
                let expect = if wizard || frame > 0 { vec![] } else { vec![on.clone()] };
                assert_eq!(tunes, expect, "{why}, frame {frame}");
            }
            assert!(!d.p.app.thetis_tune_button.waiting(), "{why}: nothing waits any more");
            // Back to rest, on the same button: the server ends the TUNE with the PA in standby, the
            // wizard goes, and the PA is put back once.
            server.send_modify(|s| (s.thetis_tune, s.rf2k_operate) = (!wizard, false));
            d.now += Duration::from_secs(2);
            d.p.app.frame_ptt_with(false, d.now);
            let mut back = d.p.sent();
            server.send_modify(|s| s.thetis_tune = false);
            d.wizard(false);
            for _ in 0..40 {
                d.now += Duration::from_millis(100);
                d.p.app.frame_ptt_with(false, d.now);
                back.extend(d.p.sent());
            }
            assert_eq!(back, [format!("{:?}", Command::Rf2kOperate(true))], "{why}: the PA back");
            server.send_modify(|s| s.rf2k_operate = true);
            d.p.app.frame_ptt_with(false, d.now);
        }
    }
    let sync = include_str!("sync_state.rs");
    assert!(!sync.contains("self.tick_thetis_tune("), "not before the wizard is drawn");
}

/// Under the wizard a key of a panel or of MIDI starts and sets nothing: no Tune, no function, no
/// turn, and the keys of a PTT only let go. A Tune this client started stops, one of another goes
/// on, and the Morse key is up until a PTT is free again. After it they work as before. Twice.
#[test]
fn under_the_wizard_keys_only_let_go() {
    let file = settings_file();
    let mut d = Desk::new(&file);
    let (midi, rx) = std::sync::mpsc::channel();
    d.p.app.midi.event_rx = rx;
    let state = |d: &mut Desk, tune: bool| {
        let (tx, rx) = tokio::sync::watch::channel(sdr_remote_logic::state::RadioState::default());
        tx.send_modify(|s| (s.connected, s.power_on, s.thetis_tune_known, s.thetis_tune) = (true, true, true, tune));
        d.p.app.state_rx = rx;
        tx
    };
    use crate::midi::MidiEvent;
    for pass in 0..2 {
        for ours in [true, false] {
            let why = format!("pass {pass} ours {ours}");
            let server = state(&mut d, false);
            if ours {
                d.p.press("P1", "key3");
                assert_eq!(d.p.sent(), [format!("{:?}", Command::ThetisTune(true))], "{why}");
            }
            server.send_modify(|s| s.thetis_tune = true);
            d.p.app.tick_thetis_tune(d.now);
            d.wizard(true);
            for stops in [ours, false] {
                d.p.app.frame_ptt_with(false, d.now);
                let off = format!("{:?}", Command::ThetisTune(false));
                assert_eq!(d.p.sent(), if stops { vec![off] } else { vec![] }, "{why}: it opens, and stays open");
            }
            assert!(d.p.app.paddle.is_off(), "{why}: the Morse key");
            server.send_modify(|s| s.thetis_tune = !ours);
            for (control, value) in [("key3", InputValue::Press(true)), ("key3", InputValue::Press(false)), ("key4", InputValue::Press(true)), ("key4", InputValue::Press(false)), ("key0", InputValue::Press(true))] {
                d.p.input("P1", control, value);
            }
            d.p.turn("knob0", 3);
            for event in [
                MidiEvent::Button(RadioFunction::TuneToggle, 127),
                MidiEvent::Button(RadioFunction::TuneToggle, 0),
                MidiEvent::Button(RadioFunction::Rx1Audio, 127),
                MidiEvent::Button(RadioFunction::Ptt, 127),
                MidiEvent::Slider(RadioFunction::VfoAVolume, 20),
                MidiEvent::Encoder(RadioFunction::VfoAVolume, 3),
            ] {
                midi.send(event).unwrap();
            }
            d.p.app.process_midi_events();
            assert_eq!(d.p.sent(), Vec::<String>::new(), "{why}: nothing under it");
            let l = *d.p.app.tx_latches(0).0;
            assert!(!l.midi && !l.surface && d.p.app.surface_memory.ptt.is_empty(), "{why}: {l:?}");
            server.send_modify(|s| s.thetis_tune = false);
            d.wizard(false);
            d.rest(0);
            assert!(!d.p.app.paddle.is_off(), "{why}: free again");
            midi.send(MidiEvent::Button(RadioFunction::Ptt, 127)).unwrap();
            d.p.app.process_midi_events();
            assert_eq!(d.frame(0, false, None).len(), 2, "{why}: MIDI works again");
            // A key of the panel that held a PTT holds none once it is let go under the wizard.
            d.p.input("P1", "key1", InputValue::Press(true));
            d.wizard(true);
            d.frame(0, false, None);
            assert!(!d.p.app.surface_memory.ptt.is_empty(), "{why}: still down");
            d.p.input("P1", "key1", InputValue::Press(false));
            assert!(d.p.app.surface_memory.ptt.is_empty(), "{why}: let go");
            d.wizard(false);
            d.rest(0);
            midi.send(MidiEvent::Button(RadioFunction::Ptt, 127)).unwrap();
            d.p.app.process_midi_events();
            d.frame(0, false, None);
            // Its release under the wizard is heard, not lost for after it.
            d.wizard(true);
            midi.send(MidiEvent::Button(RadioFunction::Ptt, 0)).unwrap();
            d.p.app.process_midi_events();
            assert_eq!(d.frame(0, false, None).len(), 2, "{why}: off");
            d.wizard(false);
            d.rest(0);
            d.p.turn("knob0", 1);
            assert_eq!(d.p.sent().len(), 1, "{why}: the knob works again");
        }
    }
}

/// The main window decides, and reads what is down in a radio's own window from there: the space
/// bar or the mouse button down only in that window keeps the PTT off, for both radios' windows,
/// and the frame passes both. Twice.
#[test]
fn what_is_held_in_a_radios_window_is_read_from_the_main_window() {
    use super::arranger::SnapWindow;
    let pos = egui::pos2(5.0, 5.0);
    let space = |pressed| egui::Event::Key { key: egui::Key::Space, physical_key: None, pressed, repeat: false, modifiers: Default::default() };
    let mouse = |pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
    let windows: Vec<egui::ViewportId> =
        [SnapWindow::Yaesu1, SnapWindow::Yaesu2].into_iter().map(|w| SdrRemoteApp::snap_viewport_id(w).unwrap()).collect();
    for &window in &windows {
        let ctx = egui::Context::default();
        let viewports = || [egui::ViewportId::ROOT, windows[0], windows[1]].into_iter().map(|id| (id, Default::default())).collect();
        let run = |id: egui::ViewportId, events: Vec<egui::Event>, read: &[egui::ViewportId]| {
            let mut held = None;
            let _ = ctx.run(egui::RawInput { viewport_id: id, viewports: viewports(), events, ..Default::default() }, |ctx| {
                held = Some(super::helpers::ptt_source_held(ctx, read))
            });
            held.unwrap()
        };
        for pass in 0..2 {
            for (down, up) in [(vec![space(true)], vec![space(false)]), (vec![egui::Event::PointerMoved(pos), mouse(true)], vec![mouse(false)])] {
                run(window, down, &[]);
                assert!(run(egui::ViewportId::ROOT, vec![], &windows), "pass {pass}: down in {window:?}, read from the main window");
                assert!(!run(egui::ViewportId::ROOT, vec![], &[]), "pass {pass}: and only through that window");
                run(window, up, &[]);
                assert!(!run(egui::ViewportId::ROOT, vec![], &windows), "pass {pass}: up again");
            }
        }
    }
    let src = include_str!("update.rs").replace("\r\n", "\n");
    let frame = &src[src.find("    pub(super) fn frame_ptt(&mut self, ctx: &egui::Context) -> bool {").unwrap()..src.find("    pub(super) fn drive_ptt(&mut self) {").unwrap()];
    // Which windows are read, and that a drawn one is, `a_radio_window_is_read_only_when_drawn` holds.
    assert!(frame.contains("let windows = self.ptt_windows();"), "the windows drawn");
    assert!(frame.contains("super::helpers::ptt_source_held(ctx, &windows)"), "and they are read");
    // `update` is the frame the tests run, and that starts with no window drawn, before anything is drawn.
    assert!(src.contains("    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {\n        self.ui_frame(ctx);\n    }\n"));
    let update = &src[src.find("    pub(super) fn ui_frame(&mut self, ctx: &egui::Context) {").unwrap()..];
    let begin = update.find("self.begin_popout_frame();").expect("the frame starts");
    assert!(["show_popout", "render_", "radio_windows_and_ptt", "frame_ptt"].iter().all(|d| update.find(d).is_none_or(|at| at > begin)), "before anything is drawn or read");
}

/// What is down is read from the keyboard and the mouse of the main window and of a radio's own,
/// wherever the pointer is. Twice.
#[test]
fn what_is_held_is_read_wherever_the_pointer_is() {
    let pos = egui::pos2(5.0, 5.0);
    let mouse = |pressed, button| egui::Event::PointerButton { pos, button, pressed, modifiers: Default::default() };
    let space = |pressed| egui::Event::Key { key: egui::Key::Space, physical_key: None, pressed, repeat: false, modifiers: Default::default() };
    let left = egui::PointerButton::Primary;
    let window = egui::ViewportId::from_hash_of("yaesu_popout");
    for own_window in [false, true] {
        let ctx = egui::Context::default();
        for pass in 0..2 {
            for (events, held) in [
                (vec![], false),
                (vec![egui::Event::PointerMoved(pos), mouse(true, left)], true),
                (vec![space(true)], true),
                (vec![mouse(false, left)], true),
                (vec![space(false), mouse(true, egui::PointerButton::Secondary)], false),
                (vec![mouse(false, egui::PointerButton::Secondary)], false),
            ] {
                let id = if own_window { window } else { egui::ViewportId::ROOT };
                let viewports = [egui::ViewportId::ROOT, window].into_iter().map(|id| (id, Default::default())).collect();
                let mut read = None;
                let _ = ctx.run(egui::RawInput { viewport_id: id, viewports, events, ..Default::default() }, |ctx| read = Some(super::helpers::ptt_source_held(ctx, &[id])));
                assert_eq!(read, Some(held), "pass {pass} {own_window}");
            }
        }
    }
}

/// While a layer is set up a press on a screen to choose chooses it, the dial's too, and does
/// nothing else; a key with a function of its own in the layer is not to choose and does nothing
/// either. A press that shares its frame with the layer key already counts. Twice.
#[test]
fn a_layer_being_set_up_only_chooses() {
    let file = settings_file();
    let mut p = Panel::new(&file, "masterhub:K1:knob0:ultrabeam_step\ndisplay:K1:knob0:P1:key0\nmasterhub:P1:key0:ultrabeam_6m\nmasterhub:P1:key2:ultrabeam_6m\n\
        masterhub:D1:dial:drive\nmasterhub:D1:dialpress:ultrabeam_6m\nlayerkey:P1:key4:menu\nin:menu:masterhub:P1:key2:ultrabeam_6m\n");
    let chosen = |p: &Panel, module: &str, screen: &str| p.app.surface_setup_choice.get(&(module.to_string(), screen.to_string())).copied();
    for pass in 0..2 {
        // A frequency being chosen shows on key 0; the layer key and that key in one frame.
        p.turn("knob0", 1);
        assert!(p.app.ub_chosen.is_some(), "pass {pass}");
        p.at_once(&[("P1", "key4", InputValue::Press(true)), ("P1", "key0", InputValue::Press(true))]);
        assert_eq!(chosen(&p, "P1", "key0"), Some(true), "pass {pass}: kept");
        // Dark half the time until it is chosen; kept it stays in sight, emptied it is dark.
        let half = Duration::from_millis(super::surface_screen::BLINK_HALF_MS as u64);
        let seen = |p: &mut Panel| {
            [0, 1].map(|n| {
                p.app.surface_blink_from = Instant::now().checked_sub(half * n + half / 4).unwrap();
                (p.screen("P1", 0) != ScreenContent::blank(), p.screen("D1", 0) != sdr_remote_logic::panel_look::on_dial(ScreenContent::blank()))
            })
        };
        assert_eq!(seen(&mut p), [(true, true), (true, false)], "pass {pass}: key 0 kept, the dial not chosen yet");
        p.press("P1", "key0");
        assert_eq!(chosen(&p, "P1", "key0"), Some(false), "pass {pass}: empty");
        assert_eq!(seen(&mut p), [(false, true), (false, false)], "pass {pass}: key 0 emptied");
        p.press("P1", "key2");
        assert_eq!(chosen(&p, "P1", "key2"), None, "pass {pass}: nothing to choose there");
        p.press("D1", "dialpress");
        assert_eq!(chosen(&p, "D1", "dial"), Some(true), "pass {pass}: the dial");
        p.turn("knob0", 1);
        p.input("D1", "dial", InputValue::Relative(1));
        assert_eq!((p.sent(), p.app.ub_chosen), (Vec::<String>::new(), None), "pass {pass}: and nothing else");
        p.press("P1", "key4");
        assert_eq!(chosen(&p, "P1", "key0"), None, "pass {pass}: not saved, so dropped");
    }
}

/// A zone of an N4 Pro's strip with a function in the base is a screen to choose while a layer is
/// set up, as a key is; a tap on it chooses it. Twice.
#[test]
fn a_zone_of_the_strip_is_chosen_as_a_key_is() {
    let file = settings_file();
    let mut lines = "layerkey:N4:key4:menu\nn4pro:N4:key0:rx1_audio\n".to_string();
    for zone in 0..4 {
        lines += &format!("n4pro:N4:strip{zone}:rx1_audio\n");
    }
    let mut p = Panel::new(&file, &lines);
    p.app.surface_modules.push(("N4".into(), Module::N4Pro, true));
    let chosen = |p: &Panel, screen: &str| p.app.surface_setup_choice.get(&("N4".to_string(), screen.to_string())).copied();
    for pass in 0..2 {
        p.press("N4", "key4");
        for zone in 0..4 {
            let strip = format!("strip{zone}");
            p.press("N4", &strip);
            assert_eq!(chosen(&p, &strip), Some(true), "pass {pass}: {strip} kept");
        }
        p.press("N4", "key0");
        assert_eq!(chosen(&p, "key0"), Some(true), "pass {pass}: a key as well");
        p.press("N4", "key4");
        assert_eq!(chosen(&p, "strip0"), None, "pass {pass}: not saved, so dropped");
    }
}

/// While a layer is set up, the zone above a carousel's knob that is still to be chosen blinks (two
/// pictures, neither the carousel); once the layer is ready the zone is the carousel's again. Twice.
#[test]
fn a_carousel_zone_to_choose_blinks() {
    use std::time::Duration;
    let file = settings_file();
    let lines = "layerkey:N4:key4:menu\nn4pro:N4:strip0:rx1_audio\nready:other\ncarousel:n4pro:N4:knob0:on:other\n";
    let mut p = Panel::new(&file, lines);
    p.app.surface_modules.push(("N4".into(), Module::N4Pro, true));
    let panel = p.app.surface_panel("N4");
    let half = Duration::from_millis(sdr_remote_logic::radio_state::BLINK_HALF_MS as u64);
    let is_carousel = |c: &ScreenContent| matches!(c.strip, Some(Strip::Carousel { .. }));
    for pass in 0..2 {
        p.app.surface_config.ready.retain(|r| r.layer != "menu");
        p.app.surface_set_layer(&panel, None, "");
        assert!(is_carousel(&p.screen("N4", 10)), "pass {pass}: the carousel in the base");
        p.press("N4", "key4");
        p.app.surface_blink_from = Instant::now();
        let on = p.screen("N4", 10);
        p.app.surface_blink_from = Instant::now() - half;
        let off = p.screen("N4", 10);
        assert!(on != off, "pass {pass}: it blinks");
        assert!(!is_carousel(&on) && !is_carousel(&off), "pass {pass}: over the carousel");
        assert!(p.app.surface_config.set_ready("menu", &|m| m == "N4"));
        p.app.surface_set_layer(&panel, Some("menu".into()), "");
        assert!(is_carousel(&p.screen("N4", 10)), "pass {pass}: ready, the carousel's again");
    }
}

/// While a layer under a name that is no layer of the panel is set up (a carousel to `A/B`, no
/// `A`), a key to choose shows what it does in the base in the lit half and once kept, as the
/// choice takes it from there; a layer `A` of another panel changes nothing, the panel's own `A`
/// (with another function on the key) is where it comes from then. A second press empties it:
/// dark in both halves. Twice.
#[test]
fn a_key_to_choose_shows_the_layer_above_that_its_panel_has() {
    use std::time::Duration;
    let file = settings_file();
    let cases = [
        ("", None),
        ("streonor:S6:key0:nr_toggle\nlayerkey:S6:button0:A\n", None),
        ("layerkey:N4:key9:A\nin:A:n4pro:N4:key0:mode_lsb\nready:A:N4\n", Some("A")),
    ];
    for (other, above) in cases {
        let lines = format!("n4pro:N4:key0:mode_usb\ncarousel:n4pro:N4:knob0:on:A/B\n{other}");
        let mut p = Panel::new(&file, &lines);
        p.app.surface_modules.push(("N4".into(), Module::N4Pro, true));
        let panel = p.app.surface_panel("N4");
        let half = Duration::from_millis(sdr_remote_logic::radio_state::BLINK_HALF_MS as u64);
        for pass in 0..2 {
            p.app.surface_set_layer(&panel, None, "");
            let base = p.screen("N4", 0);
            p.app.surface_set_layer(&panel, above.map(str::to_string), "");
            let from = p.screen("N4", 0);
            assert!(from != ScreenContent::blank(), "pass {pass}: the layer above shows its key");
            assert_eq!(from == base, above.is_none(), "pass {pass} {other:?}: the panel's own A has another function on it");
            p.app.surface_setup_choice.clear();
            p.app.surface_set_layer(&panel, Some("A/B".into()), "");
            assert!(!p.app.surface_config.is_ready(Some("A/B"), &|m| m == "N4"), "pass {pass}: set up");
            p.app.surface_blink_from = Instant::now();
            assert_eq!(p.screen("N4", 0), from, "pass {pass} {other:?}: lit, what it is above");
            p.app.surface_blink_from = Instant::now() - half;
            assert_eq!(p.screen("N4", 0), ScreenContent::blank(), "pass {pass}: dark");
            let choice = |p: &Panel| p.app.surface_setup_choice.get(&("N4".to_string(), "key0".to_string())).copied();
            p.press("N4", "key0");
            assert_eq!(choice(&p), Some(true), "pass {pass}: kept");
            assert_eq!(p.screen("N4", 0), from, "pass {pass} {other:?}: kept, what it is above");
            p.press("N4", "key0");
            assert_eq!(choice(&p), Some(false), "pass {pass}: emptied");
            for at in [Instant::now(), Instant::now() - half] {
                p.app.surface_blink_from = at;
                assert_eq!(p.screen("N4", 0), ScreenContent::blank(), "pass {pass}: emptied, dark in both halves");
            }
        }
    }
}

/// The layer the N4 is in, taken out of its carousel while another layer under the same name
/// stays in it (`A/B` out, `A/C` in): the panel leaves it at once, for the layer above it has
/// (`A`), and its `ready` goes with the change saved; so a layer renamed to that name after it
/// is set up first, not ready by what was before. Twice, without a restart.
#[test]
fn a_layer_taken_out_of_its_carousel_is_gone_at_once() {
    let file = settings_file();
    let mut p = Panel::new(&file, "option:layered_displays:1\noption:keep_by_choice:1\nn4pro:N4:key0:mode_usb\nlayerkey:N4:key9:A\ncarousel:n4pro:N4:knob0:on:A/B,A/C\nready:A:N4\nready:A/B:N4\n");
    p.app.surface_modules.push(("N4".into(), Module::N4Pro, true));
    let panel = p.app.surface_panel("N4");
    let n4 = |m: &str| m == "N4";
    let list = |l: &[&str]| l.iter().map(|x| x.to_string()).collect::<Vec<_>>();
    for pass in 0..2 {
        if pass > 0 {
            assert!(p.app.surface_config.change_carousel("n4pro", "N4", "knob0", &list(&["A/B", "A/C"])));
            p.app.surface_config.set_ready("A/B", &n4);
            p.app.save_surface_config();
        }
        p.app.surface_set_layer(&panel, Some("A/B".into()), "");
        p.frame();
        assert_eq!(p.app.surface_layers.get(&panel).map(String::as_str), Some("A/B"), "pass {pass}: in A/B");
        assert!(!p.app.surface_config.is_ready(Some("A/C"), &n4), "pass {pass}: A/C still to be set up");
        // Out with the x of the carousel's list: an empty layer, so nothing is asked.
        p.app.surface_window_cut(WindowCut::Carousel { serial: "N4".into(), knob: Some("knob0".into()), list: list(&["A/C"]) });
        assert_eq!(p.app.surface_cut_ask, None, "pass {pass}: nothing to ask");
        // At once, before a frame: an input now cannot go into the layer that went.
        assert_eq!(p.app.surface_layers.get(&panel).map(String::as_str), Some("A"), "pass {pass}: out of the layer that went, to the layer above it");
        assert!(!p.app.surface_config.ready.iter().any(|r| r.layer == "A/B"), "pass {pass}: its ready went with it");
        let saved = SurfaceConfig::parse(&std::fs::read_to_string(super::surface_screen::surface_file().unwrap()).unwrap()).0;
        assert_eq!(saved.carousel_of("N4").map(|c| c.layers.clone()), Some(list(&["A/C"])), "pass {pass}: the file without the stop");
        assert!(!saved.ready.iter().any(|r| r.layer == "A/B"), "pass {pass}: the file without its ready");
        // A/C renamed to the name that went.
        p.app.surface_shown_panel = panel.clone();
        p.app.surface_rename_layer = "B".into();
        p.app.surface_rename("A/C");
        assert_eq!(p.app.surface_config.layers_of(&n4), ["A", "A/B"], "pass {pass}");
        assert!(!p.app.surface_config.is_ready(Some("A/B"), &n4), "pass {pass}: the renamed layer is set up first");
        let saved = SurfaceConfig::parse(&std::fs::read_to_string(super::surface_screen::surface_file().unwrap()).unwrap()).0;
        assert_eq!(saved.carousel_of("N4").map(|c| c.layers.clone()), Some(list(&["A/B"])), "pass {pass}: the renamed stop in the file");
        assert!(!saved.is_ready(Some("A/B"), &n4), "pass {pass}: not ready in the file either");
    }
}

/// A change in the panel window that would take a set-up layer its last way in (`reachable`) asks first,
/// through the same calls as its buttons: the x of a carousel stop, the "none" knob, the x of a
/// layer key. "Remove too" takes the layer and the one under it, "only this change" leaves them
/// with their choices and their ready, both let a held PTT go and take the panel out of a layer
/// that lost its way out at once; "cancel" changes nothing. Asked again by a stop with another
/// key into it, by a key into the layer above only, by a layer of nothing; refused while learning;
/// gone once the file changes; and an answer to a question no longer true does nothing. Twice each.
#[test]
fn a_window_change_asks_before_it_takes_a_set_up_layer_its_last_way_in() {
    let file = settings_file();
    let text = "option:layered_displays:1\noption:keep_by_choice:1\nn4pro:N4:key5:ptt\ncarousel:n4pro:N4:knob0:on:A/B,C\nin:A/B:keep:N4:key0\nin:A/B:empty:N4:key1\nin:A/B:layerkey:N4:key2:A/B/D\nin:A/B/D:keep:N4:key3\nready:A/B:N4\nready:A/B/D:N4\nready:C:N4\n";
    let mut p = Panel::new(&file, text);
    p.app.surface_modules.push(("N4".into(), Module::N4Pro, true));
    let panel = p.app.surface_panel("N4");
    p.app.surface_shown_panel = panel.clone();
    let n4 = |m: &str| m == "N4";
    let list = |l: &[&str]| l.iter().map(|x| x.to_string()).collect::<Vec<_>>();
    let x_of = |l: &[&str]| WindowCut::Carousel { serial: "N4".into(), knob: Some("knob0".into()), list: list(l) };
    let stops = |p: &Panel| p.app.surface_config.carousel_of("N4").map(|c| c.layers.clone()).unwrap_or_default();
    let fresh = |p: &mut Panel| {
        p.app.surface_config = SurfaceConfig::parse(text).0;
        p.app.surface_cut_ask = None;
    };
    for answer in [CutAnswer::RemoveToo, CutAnswer::OnlyTheChange, CutAnswer::Cancel] {
        for pass in 0..2 {
            let at = format!("{answer:?} pass {pass}");
            fresh(&mut p);
            p.app.surface_set_layer(&panel, None, "");
            p.input("N4", "key5", InputValue::Press(true));
            assert!(p.app.tx_latches(0).0.surface, "{at}: held");
            p.app.surface_set_layer(&panel, Some("A/B".into()), "");
            let before = p.app.surface_config.clone();
            p.app.surface_window_cut(x_of(&["C"]));
            let both = list(&["A/B", "A/B/D"]);
            let asked = Some(CutAsk { cut: x_of(&["C"]), panel: panel.clone(), before, stranded: both.clone(), removed: both, by_wizard: false });
            assert_eq!(p.app.surface_cut_ask, asked, "{at}: asked, with the layer under it");
            assert_eq!((stops(&p), p.app.surface_layers.get(&panel).cloned()), (list(&["A/B", "C"]), Some("A/B".into())), "{at}: nothing yet");
            if answer == CutAnswer::RemoveToo {
                p.app.surface_learning = true;
                p.app.surface_cut_answer(answer);
                assert_eq!((p.app.surface_cut_ask.clone(), stops(&p)), (asked.clone(), list(&["A/B", "C"])), "{at}: not while learning");
                p.app.surface_learning = false;
            }
            p.app.surface_cut_answer(answer);
            assert_eq!(p.app.surface_cut_ask, None, "{at}: answered");
            let layers = p.app.surface_config.layers_of(&n4);
            let mut choices: Vec<(String, String, bool)> = p.app.surface_config.decisions.iter().map(|d| (d.layer.clone(), d.control.clone(), d.keep)).collect();
            choices.sort();
            if answer == CutAnswer::Cancel {
                assert_eq!((stops(&p), p.app.surface_layers.get(&panel).cloned()), (list(&["A/B", "C"]), Some("A/B".into())), "{at}");
                assert!(p.app.tx_latches(0).0.surface, "{at}: still held");
            } else {
                assert_eq!(stops(&p), list(&["C"]), "{at}: out of the carousel");
                assert_eq!(p.app.surface_layers.get(&panel), None, "{at}: the panel out of it at once");
                assert!(!p.app.tx_latches(0).0.surface, "{at}: the PTT let go");
                let kept = answer == CutAnswer::OnlyTheChange;
                assert_eq!((layers.contains(&"A/B".to_string()), layers.contains(&"A/B/D".to_string())), (kept, kept), "{at}: the layers");
                let were = [("A/B", "key0", true), ("A/B", "key1", false), ("A/B/D", "key3", true)].map(|(l, c, k)| (l.to_string(), c.to_string(), k));
                assert_eq!(choices, if kept { were.to_vec() } else { Vec::new() }, "{at}: its choices, each as it was, also under it");
                assert_eq!(p.app.surface_config.is_ready(Some("A/B"), &n4), kept, "{at}: its ready");
            }
            assert!(p.app.surface_config.is_ready(Some("C"), &n4), "{at}: C as it was");
            p.input("N4", "key5", InputValue::Press(false));
        }
    }
    for pass in 0..2 {
        // Not asked: a stop of nothing, a stop with a key into it from the base.
        fresh(&mut p);
        p.app.surface_window_cut(x_of(&["A/B"]));
        assert_eq!((p.app.surface_cut_ask.clone(), stops(&p)), (None, list(&["A/B"])), "pass {pass}: C has nothing");
        fresh(&mut p);
        assert!(p.app.surface_config.set_layer_key(None, "N4", "key8", "A"));
        assert!(p.app.surface_config.set_layer_key(Some("A"), "N4", "key7", "A/B"));
        p.app.surface_window_cut(x_of(&["C"]));
        assert_eq!((p.app.surface_cut_ask.clone(), stops(&p)), (None, list(&["C"])), "pass {pass}: a key into A/B, from A");
        // Asked: only a key into the layer above it.
        fresh(&mut p);
        assert!(p.app.surface_config.set_layer_key(None, "N4", "key8", "A"));
        p.app.surface_window_cut(x_of(&["C"]));
        assert!(p.app.surface_cut_ask.is_some(), "pass {pass}: a key into A is no way into A/B");
        // The "none" knob, and the x of the last key into a layer.
        fresh(&mut p);
        p.app.surface_window_cut(WindowCut::Carousel { serial: "N4".into(), knob: None, list: list(&["A/B", "C"]) });
        assert_eq!(p.app.surface_cut_ask.as_ref().map(|a| a.stranded.clone()), Some(list(&["A/B", "A/B/D"])), "pass {pass}: no knob");
        fresh(&mut p);
        let i = p.app.surface_config.layer_keys.iter().position(|k| k.target == "A/B/D").unwrap();
        p.app.surface_window_cut(WindowCut::LayerKey(i));
        assert_eq!(p.app.surface_cut_ask.as_ref().map(|a| a.stranded.clone()), Some(list(&["A/B/D"])), "pass {pass}: its key");
        // Gone once the file changes; an answer to a question no longer true does nothing.
        p.app.surface_rename_layer = "E".into();
        p.app.surface_rename("C");
        assert_eq!(p.app.surface_cut_ask, None, "pass {pass}: a rename ends the question");
        p.app.surface_window_cut(WindowCut::LayerKey(i));
        assert!(p.app.surface_config.set_layer_key(Some("A/B"), "N4", "key8", "A/B/D"));
        p.app.surface_cut_answer(CutAnswer::RemoveToo);
        assert!(p.app.surface_config.layers_of(&n4).contains(&"A/B/D".to_string()), "pass {pass}: not removed by a stale answer");
        assert_eq!(p.app.surface_config.layer_keys.iter().filter(|k| k.target == "A/B/D").count(), 2, "pass {pass}: nor its key");
    }
}

/// What the question names and for whom, on one app throughout. A stop taken from a layer whose
/// child the panel can still come into names the layer alone, and "remove too" says it takes the
/// child as well; a back key in that child is a way into the layer, as a press on it shows, so
/// nothing is asked then. The x of a back key asks only when its key opened a set-up layer; so does
/// removing a layer whose back key was the way into the one above it, and choosing a layer again
/// that kept the key into one under it. Learning on the tab over the last key into a set-up layer
/// asks first (a function, a group key, and the turn that makes the first carousel and so takes its
/// knob's press), and changes nothing, in memory, in the file or of a held PTT, until answered. A
/// question holds for its panel: another panel on the tab, a module of its panel gone or any module
/// come drops it unanswered; a second question takes the place of the first; and a new session
/// leaves an open question and the file as they are. Twice each.
#[test]
fn a_window_question_names_what_goes_and_holds_for_its_panel() {
    use super::surface_screen::LearningKey;
    use sdr_remote_logic::state::RadioState;
    let file = settings_file();
    let list = |l: &[&str]| l.iter().map(|x| x.to_string()).collect::<Vec<_>>();
    let n4 = |m: &str| m == "N4";
    let mut p = Panel::new(&file, "");
    let (tx, rx) = tokio::sync::watch::channel(RadioState::default());
    p.app.state_rx = rx;
    let mut there = RadioState::default();
    there.connected = true;
    // The same app each time, with the file set anew and saved.
    let reset = |p: &mut Panel, text: &str| -> String {
        if !p.app.surface_modules.iter().any(|m| m.0 == "N4") {
            p.app.surface_modules.push(("N4".into(), Module::N4Pro, true));
        }
        let (config, unread) = SurfaceConfig::parse(text);
        assert!(unread.is_empty(), "{unread:?}");
        p.app.surface_config = config;
        p.app.surface_cut_ask = None;
        p.app.surface_layers.clear();
        p.app.surface_carousel_knob.clear();
        p.app.surface_adding_turn = None;
        p.app.save_surface_config();
        let panel = p.app.surface_panel("N4");
        p.app.surface_shown_panel = panel.clone();
        panel
    };
    let on_disk = || std::fs::read_to_string(super::surface_screen::surface_file().unwrap()).unwrap();
    let x_of = |l: &[&str]| WindowCut::Carousel { serial: "N4".into(), knob: Some("knob0".into()), list: list(l) };
    let stops = |p: &Panel| p.app.surface_config.carousel_of("N4").map(|c| c.layers.clone()).unwrap_or_default();
    let asked = |p: &Panel| p.app.surface_cut_ask.as_ref().map(|a| (a.stranded.clone(), a.removed.clone()));
    let tree = "carousel:n4pro:N4:knob0:on:A,A/B,C\nin:A:keep:N4:key0\nin:A/B:keep:N4:key1\nready:A:N4\nready:A/B:N4\nready:C:N4\n";
    for pass in 0..2 {
        // Stop A out: A/B is still a stop, A no longer reachable; "remove too" takes A/B along.
        for answer in [CutAnswer::RemoveToo, CutAnswer::OnlyTheChange] {
            reset(&mut p, tree);
            p.app.surface_window_cut(x_of(&["A/B", "C"]));
            assert_eq!(asked(&p), Some((list(&["A"]), list(&["A", "A/B"]))), "pass {pass} {answer:?}: A named, A and A/B to go");
            p.app.surface_cut_answer(answer);
            let layers = p.app.surface_config.layers_of(&n4);
            if answer == CutAnswer::RemoveToo {
                assert_eq!((stops(&p), layers), (list(&["C"]), list(&["C"])), "pass {pass}: both went, as said");
            } else {
                assert_eq!((stops(&p), layers), (list(&["A/B", "C"]), list(&["A", "A/B", "C"])), "pass {pass}: only the stop");
            }
        }
        // With a back key in A/B the panel comes into A from there: nothing to ask.
        let with_back = format!("{tree}back:A/B:N4:key4\n");
        let panel = reset(&mut p, &with_back);
        p.app.surface_window_cut(x_of(&["A/B", "C"]));
        assert_eq!((asked(&p), stops(&p)), (None, list(&["A/B", "C"])), "pass {pass}: A reached through A/B");
        p.app.surface_set_layer(&panel, Some("A/B".into()), "");
        p.press("N4", "key4");
        assert_eq!(p.app.surface_layers.get(&panel).map(String::as_str), Some("A"), "pass {pass}: the back key goes into A");
        // Removing A/B takes that back key, A's only way in: asked first; refused while learning.
        let panel = reset(&mut p, &format!("{with_back}carousel:n4pro:N4:knob0:on:A/B,C\nin:A/B:n4pro:N4:key6:mode_usb\n"));
        p.app.surface_learning = true;
        p.app.surface_window_cut(WindowCut::RemoveLayer("A/B".into()));
        assert_eq!((asked(&p), stops(&p)), (None, list(&["A/B", "C"])), "pass {pass}: not while learning");
        p.app.surface_learning = false;
        // Nor while a carousel's key is being chosen: that choice writes the file under the answer.
        p.app.surface_picking_carousel = Some(("N4".to_string(), super::surface_screen::CarouselPick::Show));
        p.app.surface_window_cut(WindowCut::RemoveLayer("A/B".into()));
        assert_eq!((asked(&p), stops(&p)), (None, list(&["A/B", "C"])), "pass {pass}: not while a carousel's key is chosen");
        p.app.surface_picking_carousel = None;
        p.app.surface_set_layer(&panel, Some("A/B".into()), "");
        let typed = p.app.surface_config.mappings.iter().find(|m| m.layer.as_deref() == Some("A/B")).expect("its mapping").clone();
        p.app.surface_inverse_edit = Some(super::surface_screen::InverseEdit::of(&typed));
        p.app.surface_window_cut(WindowCut::RemoveLayer("A/B".into()));
        assert_eq!(asked(&p), Some((list(&["A"]), list(&["A"]))), "pass {pass}: removing A/B strands A");
        assert_eq!(stops(&p), list(&["A/B", "C"]), "pass {pass}: nothing yet");
        p.app.surface_cut_answer(CutAnswer::OnlyTheChange);
        assert_eq!((stops(&p), p.app.surface_config.layers_of(&n4)), (list(&["C"]), list(&["A", "C"])), "pass {pass}: A/B went, A stays");
        assert_eq!(p.app.surface_layers.get(&panel), None, "pass {pass}: the panel up out of it, and out of A, which has no way out left");
        assert!(p.app.surface_inverse_edit.is_none(), "pass {pass}: the text typed for a control in it went, as with its button");
        // Choosing A/B again takes the key it kept into A/C: asked first.
        reset(&mut p, "carousel:n4pro:N4:knob0:on:A/B,C\nin:A:layerkey:N4:key2:A/C\nin:A/B:keep:N4:key2\nin:A/C:keep:N4:key8\nready:A/B:N4\nready:A/C:N4\n");
        p.app.surface_redo_layer("A/B");
        assert!(asked(&p).is_some_and(|(s, _)| s.contains(&"A/C".to_string())), "pass {pass}: choose again asks: {:?}", asked(&p));
        assert!(p.app.surface_config.is_ready(Some("A/B"), &n4), "pass {pass}: nothing yet");
        p.app.surface_cut_answer(CutAnswer::OnlyTheChange);
        assert!(!p.app.surface_config.is_ready(Some("A/B"), &n4) && !p.app.surface_config.reachable("A/C", &n4), "pass {pass}: chosen again");
        // Setting up a layer (renamed, so not ready) that kept the key into A/C, now emptied: asked first.
        let panel = reset(&mut p, "carousel:n4pro:N4:knob0:on:A/B,C\nin:A:layerkey:N4:key2:A/C\nin:A/B:keep:N4:key2\nin:A/C:keep:N4:key8\nready:A/C:N4\n");
        p.app.surface_set_layer(&panel, Some("A/B".into()), "");
        let key2 = ("N4".to_string(), "key2".to_string());
        let choice = |p: &Panel| p.app.surface_setup_choice.get(&key2).copied();
        p.app.surface_setup_choice.insert(key2.clone(), false);
        p.app.surface_save_setup();
        assert!(asked(&p).is_some_and(|(s, _)| s.contains(&"A/C".to_string())), "pass {pass}: an empty choice asks: {:?}", asked(&p));
        assert!(!p.app.surface_config.is_ready(Some("A/B"), &n4), "pass {pass}: not set up yet");
        p.app.surface_cut_answer(CutAnswer::Cancel);
        assert_eq!((choice(&p), p.app.surface_config.is_ready(Some("A/B"), &n4)), (Some(false), false), "pass {pass}: cancelled, the choice still there");
        // The choice changed while asked: the answer holds for the choices as they are, and those
        // strand nothing now, so it was another question.
        p.app.surface_save_setup();
        p.app.surface_setup_choice.insert(key2.clone(), true);
        p.app.surface_cut_answer(CutAnswer::OnlyTheChange);
        assert_eq!((asked(&p), p.app.surface_config.is_ready(Some("A/B"), &n4)), (None, false), "pass {pass}: an answer to choices that changed does nothing");
        p.app.surface_setup_choice.insert(key2.clone(), false);
        p.app.surface_save_setup();
        p.app.surface_cut_answer(CutAnswer::OnlyTheChange);
        assert!(p.app.surface_config.is_ready(Some("A/B"), &n4) && !p.app.surface_config.reachable("A/C", &n4), "pass {pass}: set up, empty");
        assert_eq!(choice(&p), None, "pass {pass}: its choices gone, as when saved without a question");
        // Chosen again without leaving the layer: nothing chosen yet.
        p.app.surface_redo_layer("A/B");
        assert_eq!((asked(&p), choice(&p), p.app.surface_config.is_ready(Some("A/B"), &n4)), (None, None, false), "pass {pass}: to choose again");

        // Removing too goes on to what the removal strands in turn: X's way in was X/A's back key, which
        // also works in X/A/B, so the stop X/A out strands X/A alone, but taking X/A and X/A/B strands X.
        reset(&mut p, "carousel:n4pro:N4:knob0:on:X/A,X/A/B,C\nin:X:keep:N4:key0\nin:X/A:keep:N4:key1\nin:X/A/B:keep:N4:key2\nback:X/A:N4:key4\nready:X:N4\nready:X/A:N4\nready:X/A/B:N4\nready:C:N4\n");
        p.app.surface_window_cut(x_of(&["X/A/B", "C"]));
        assert_eq!(asked(&p), Some((list(&["X/A"]), list(&["X", "X/A", "X/A/B"]))), "pass {pass}: what removing too takes, to the end");
        p.app.surface_cut_answer(CutAnswer::RemoveToo);
        assert_eq!((stops(&p), p.app.surface_config.layers_of(&n4)), (list(&["C"]), list(&["C"])), "pass {pass}: all of it, as said");

        // The x of a back key: nothing lost, nothing asked, and the key that opened A is its way out again.
        let panel = reset(&mut p, "layerkey:N4:key0:A\nback:A:N4:key4\nin:A:keep:N4:key1\nready:A:N4\n");
        p.app.surface_set_layer(&panel, Some("A".into()), "");
        p.app.surface_window_cut(WindowCut::BackKey("A".into()));
        assert_eq!((asked(&p), p.app.surface_config.back_keys.len()), (None, 0), "pass {pass}: a back key, nothing lost");
        assert_eq!(p.app.surface_layers.get(&panel).map(String::as_str), Some("A"), "pass {pass}: still in A, its key the way out");
        p.press("N4", "key0");
        assert_eq!(p.app.surface_layers.get(&panel), None, "pass {pass}: out with the key that opened it");
        // Its key opened A/B in A, freed by the back key: the x takes A/B its only key, asked first.
        reset(&mut p, "layerkey:N4:key0:A\nback:A:N4:key4\nin:A:layerkey:N4:key0:A/B\nin:A/B:keep:N4:key1\nready:A/B:N4\n");
        p.app.surface_window_cut(WindowCut::BackKey("A".into()));
        assert_eq!(asked(&p), Some((list(&["A/B"]), list(&["A/B"]))), "pass {pass}: the x of a back key that strands");
        assert_eq!(p.app.surface_config.back_keys.len(), 1, "pass {pass}: nothing yet");
        p.app.surface_cut_answer(CutAnswer::OnlyTheChange);
        assert!(p.app.surface_config.back_keys.is_empty() && !p.app.surface_config.reachable("A/B", &n4), "pass {pass}: answered");
        assert!(p.app.surface_config.layers_of(&n4).contains(&"A/B".to_string()), "pass {pass}: A/B with its choice");

        // Learning over the only key into A: a function, a group key (through the group wizard), and
        // a turn that makes the first carousel on the knob whose press opens A.
        let one_key = "n4pro:N4:key5:ptt\nlayerkey:N4:key0:A\nin:A:keep:N4:key1\nready:A:N4\n";
        let on_press = "n4pro:N4:key5:ptt\nlayerkey:N4:knobpress0:A\nin:A:keep:N4:key1\nready:A:N4\n";
        for how in ["function", "group", "carousel"] {
            let panel = reset(&mut p, if how == "carousel" { on_press } else { one_key });
            let learn = |p: &mut Panel| {
                match how {
                    "function" => {
                        p.app.surface_learning = true;
                        p.app.surface_learn_action = RadioFunction::ModeCycle;
                    }
                    "group" => {
                        p.app.surface_shown_panel = p.app.surface_panel("N4");
                        p.app.surface_group_wizard_start(None, false);
                        p.app.surface_group_wizard.as_mut().expect("runs").name = "G".into();
                        p.app.surface_group_wizard_next();
                    }
                    _ => p.app.surface_learning_layer_key = Some(LearningKey::Layer("B".into())),
                }
                // In the window, drawn each frame: a question nobody shows would go.
                p.app.surface_window.shown = true;
                if how == "carousel" {
                    p.input("N4", "knob0", InputValue::Relative(1));
                } else {
                    p.input("N4", "key0", InputValue::Press(true));
                    p.app.surface_window.shown = true;
                    p.input("N4", "key0", InputValue::Press(false));
                }
                if how == "group" {
                    p.app.surface_window.shown = true;
                    p.app.surface_group_wizard_next();
                    p.app.surface_group_wizard_next();
                    p.app.surface_group_wizard_done();
                }
            };
            let at = format!("pass {pass} {how}");
            // The group wizard lets go of a PTT as it starts and takes every input while it runs, so
            // no PTT is held through its question; the other two hold it.
            let holds = how != "group";
            // The knob chosen on the tab, once: it stays chosen through the question.
            let knob = (how == "carousel").then(|| "knob0".to_string());
            if let Some(k) = &knob {
                p.app.surface_carousel_knob.insert("N4".into(), k.clone());
            }
            let chosen = |p: &Panel| p.app.surface_carousel_knob.get("N4").cloned();
            let (before, written) = (p.app.surface_config.clone(), on_disk());
            p.input("N4", "key5", InputValue::Press(true));
            learn(&mut p);
            assert_eq!(asked(&p), Some((list(&["A"]), list(&["A"]))), "{at}: asked");
            assert_eq!((&p.app.surface_config, on_disk()), (&before, written.clone()), "{at}: nothing learned yet, in memory or in the file");
            assert_eq!(p.app.tx_latches(0).0.surface, holds, "{at}: the PTT still held while asked");
            assert!(!p.app.surface_learning && p.app.surface_group_wizard.is_none() && p.app.surface_learning_layer_key.is_none(), "{at}: the learning ended");
            assert!(p.app.surface_adding_turn.is_none() && p.app.surface_layers.get(&panel).is_none(), "{at}: no turn begun, the panel where it was");
            assert_eq!(chosen(&p), knob, "{at}: the knob still chosen");
            p.app.surface_cut_answer(CutAnswer::Cancel);
            assert_eq!((asked(&p), &p.app.surface_config, on_disk()), (None, &before, written.clone()), "{at}: cancelled, as it was");
            assert_eq!(chosen(&p), knob, "{at}: the knob still chosen after cancel");
            assert_eq!(p.app.tx_latches(0).0.surface, holds, "{at}: still held after cancel");
            learn(&mut p);
            assert_eq!(p.app.tx_latches(0).0.surface, holds, "{at}: held while asked again");
            p.app.surface_cut_answer(CutAnswer::OnlyTheChange);
            assert!(!p.app.surface_config.reachable("A", &n4), "{at}: learned");
            match how {
                "function" => assert_eq!(p.app.surface_config.function_of("n4pro", "N4", "key0", None), Some(RadioFunction::ModeCycle), "{at}: the function"),
                "group" => assert!(p.app.surface_config.group_named("G").is_some(), "{at}: the group"),
                _ => {
                    assert_eq!(stops(&p), list(&["B"]), "{at}: the stop");
                    assert_eq!(p.app.surface_layers.get(&panel), None, "{at}: the panel stays where it was, asked and answered");
                }
            }
            assert!(p.app.surface_config.layers_of(&n4).contains(&"A".to_string()), "{at}: A left as it was");
            assert!(!p.app.tx_latches(0).0.surface, "{at}: the PTT let go");
            assert_eq!(SurfaceConfig::parse(&on_disk()).0, p.app.surface_config, "{at}: saved");
            p.input("N4", "key5", InputValue::Press(false));
        }
        // A key that strands nothing is learned at once, and the first carousel on a free knob too.
        reset(&mut p, one_key);
        p.app.surface_learning = true;
        p.app.surface_learn_action = RadioFunction::ModeCycle;
        p.app.surface_window.shown = true;
        p.input("N4", "key2", InputValue::Press(true));
        assert!(asked(&p).is_none() && p.app.surface_config.function_of("n4pro", "N4", "key2", None) == Some(RadioFunction::ModeCycle), "pass {pass}: learned at once");
        let panel = reset(&mut p, one_key);
        p.app.surface_carousel_knob.insert("N4".into(), "knob0".into());
        p.app.surface_learning_layer_key = Some(LearningKey::Layer("B".into()));
        p.app.surface_window.shown = true;
        p.input("N4", "knob0", InputValue::Relative(1));
        assert_eq!((asked(&p), stops(&p)), (None, list(&["B"])), "pass {pass}: a free knob's first stop at once");
        assert_eq!(p.app.surface_layers.get(&panel).map(String::as_str), Some("B"), "pass {pass}: and the panel there");

        // For its panel only: another panel on the tab, a module of its panel gone, a module come.
        let panel = reset(&mut p, tree);
        // A module of another panel, told to the file as a module that came is, so it keeps its
        // panel once it is gone; without the question that a module coming drops.
        let other = format!("X{pass}");
        p.app.surface_modules.push((other.clone(), Module::StreonorS6, true));
        p.app.surface_config.know(&other, Module::StreonorS6);
        let others_panel = p.app.surface_panel(&other);
        assert_ne!(others_panel, panel, "pass {pass}: another panel");
        let before = p.app.surface_config.clone();
        p.app.surface_window_cut(x_of(&["A/B", "C"]));
        p.app.surface_shown_panel = "another".into();
        p.app.surface_cut_answer(CutAnswer::OnlyTheChange);
        assert_eq!((asked(&p), &p.app.surface_config), (None, &before), "pass {pass}: an answer on another panel does nothing");
        p.app.surface_shown_panel = panel.clone();
        p.app.surface_window_cut(x_of(&["A/B", "C"]));
        p.app.surface_window.shown = true;
        p.frame();
        assert!(asked(&p).is_some(), "pass {pass}: held while the window shows its panel");
        // The tab drawn in each of these frames, as it is while it is open: each question goes by
        // its own wiper, not because nothing shows it.
        p.app.surface_shown_panel = "another".into();
        p.app.surface_window.shown = true;
        p.frame();
        assert_eq!((asked(&p), &p.app.surface_config), (None, &before), "pass {pass}: the tab on another panel drops it");
        p.app.surface_shown_panel = panel.clone();
        p.app.surface_window_cut(x_of(&["A/B", "C"]));
        // A module of another panel gone leaves it, and it is still of that panel when it has gone.
        p.events.send(SurfaceEvent::Gone { serial: other.clone() }).unwrap();
        p.app.surface_window.shown = true;
        p.frame();
        assert!(!p.app.surface_modules.iter().any(|m| m.0 == other), "pass {pass}: gone");
        assert_eq!(p.app.surface_panel(&other), others_panel, "pass {pass}: of its own panel still");
        assert!(asked(&p).is_some(), "pass {pass}: a module of another panel gone leaves it");
        p.events.send(SurfaceEvent::Gone { serial: "N4".into() }).unwrap();
        p.app.surface_window.shown = true;
        p.frame();
        assert_eq!((asked(&p), &p.app.surface_config), (None, &before), "pass {pass}: its module gone, the question with it");
        reset(&mut p, tree);
        p.app.surface_window_cut(x_of(&["A/B", "C"]));
        p.events.send(SurfaceEvent::Appeared { serial: format!("S{pass}"), module: Module::StreonorS6, software_ok: true }).unwrap();
        p.app.surface_window.shown = true;
        p.frame();
        p.app.surface_cut_answer(CutAnswer::OnlyTheChange);
        assert_eq!((asked(&p), stops(&p)), (None, list(&["A", "A/B", "C"])), "pass {pass}: a module come drops it, the answer after does nothing");
        // A second question takes the place of the first: only the second is made.
        reset(&mut p, tree);
        p.app.surface_window_cut(x_of(&["A/B", "C"]));
        p.app.surface_window_cut(WindowCut::Carousel { serial: "N4".into(), knob: None, list: list(&["A", "A/B", "C"]) });
        assert_eq!(asked(&p), Some((list(&["A", "A/B"]), list(&["A", "A/B"]))), "pass {pass}: the second question, C a stop of nothing");
        p.app.surface_cut_answer(CutAnswer::OnlyTheChange);
        assert_eq!(p.app.surface_config.carousel_of("N4"), None, "pass {pass}: the second change made");
        assert_eq!(p.app.surface_config.layers_of(&n4), list(&["A", "A/B"]), "pass {pass}: and not the first: C went with its only stop");
        // A new session, twice: the question and the file stay as they are, and the answer still holds.
        reset(&mut p, tree);
        p.app.surface_window_cut(x_of(&["A/B", "C"]));
        let open = p.app.surface_cut_ask.clone();
        let before = p.app.surface_config.clone();
        for _ in 0..2 {
            there.session_generation += 1;
            there.session_started_at = Some(Instant::now());
            tx.send(there.clone()).unwrap();
            p.app.sync_state();
            assert_eq!((&p.app.surface_cut_ask, &p.app.surface_config), (&open, &before), "pass {pass}: a new session");
        }
        p.app.surface_cut_answer(CutAnswer::OnlyTheChange);
        assert_eq!(stops(&p), list(&["A/B", "C"]), "pass {pass}: answered after it");
    }
}

/// The one place every change is saved at sees a change that takes a set-up layer its last way in
/// without the question, whatever path it came by: here the key into it taken from the file by hand.
/// It does so also after a change that was asked about and answered: what that one may strand holds
/// for that one only.
#[test]
#[should_panic(expected = "without the question")]
fn a_save_that_takes_a_last_way_in_unasked_is_caught() {
    let file = settings_file();
    let mut p = Panel::new(&file, "carousel:n4pro:N4:knob0:on:A,C\nin:A:keep:N4:key0\nin:C:keep:N4:key1\nlayerkey:N4:key2:D\nin:D:keep:N4:key3\nready:A:N4\nready:C:N4\nready:D:N4\n");
    p.app.surface_modules.push(("N4".into(), Module::N4Pro, true));
    p.app.surface_shown_panel = p.app.surface_panel("N4");
    p.app.save_surface_config();
    p.app.surface_window_cut(WindowCut::Carousel { serial: "N4".into(), knob: Some("knob0".into()), list: vec!["C".into()] });
    p.app.surface_cut_answer(CutAnswer::OnlyTheChange);
    assert!(!p.app.surface_config.reachable("A", &|m| m == "N4"), "answered");
    p.app.surface_config.layer_keys.clear();
    p.app.save_surface_config();
}

/// While a change that was asked about is made, its saves may strand what the question named and
/// nothing more: a layer it did not name is caught also then, also with another layer allowed.
#[test]
#[should_panic(expected = "\"D (")]
fn a_save_during_an_answer_that_strands_a_layer_it_did_not_name_is_caught() {
    let file = settings_file();
    let mut p = Panel::new(&file, "carousel:n4pro:N4:knob0:on:A,C\nin:A:keep:N4:key0\nin:C:keep:N4:key1\nlayerkey:N4:key2:D\nin:D:keep:N4:key3\nready:A:N4\nready:C:N4\nready:D:N4\n");
    p.app.surface_modules.push(("N4".into(), Module::N4Pro, true));
    let panel = p.app.surface_panel("N4");
    p.app.save_surface_config();
    p.app.surface_cut_allowed = Some((panel, vec!["A".into()]));
    p.app.surface_config.carousels[0].layers.retain(|l| l != "A");
    p.app.save_surface_config();
    p.app.surface_config.layer_keys.clear();
    p.app.save_surface_config();
}

/// A layer allowed to go on one panel is not allowed on another with a layer of the same name.
#[test]
#[should_panic(expected = "\"A (")]
fn a_layer_allowed_on_one_panel_is_caught_on_another() {
    let file = settings_file();
    let mut p = Panel::new(&file, "carousel:n4pro:N4:knob0:on:A,C\nin:A:keep:N4:key0\nin:C:keep:N4:key1\nready:A:N4\nready:C:N4\nlayerkey:P1:key0:A\nin:A:keep:P1:key1\nready:A\n");
    p.app.surface_modules.push(("N4".into(), Module::N4Pro, true));
    let hub = p.app.surface_panel("P1");
    assert_ne!(hub, p.app.surface_panel("N4"), "two panels");
    p.app.save_surface_config();
    p.app.surface_cut_allowed = Some((hub, vec!["A".into()]));
    p.app.surface_config.carousels[0].layers.retain(|l| l != "A");
    p.app.save_surface_config();
}

/// An ordinary save is not caught: after a change asked about and answered, which stranded a layer
/// on purpose, nor after a module told its kind, which changes what a key does without a line of the
/// file changing (a back key of a module not known yet counted as the MasterHub's). Twice.
#[test]
fn an_ordinary_save_after_an_answer_or_a_module_told_is_not_caught() {
    let file = settings_file();
    for pass in 0..2 {
        let mut p = Panel::new(&file, "carousel:n4pro:N4:knob0:on:A,C\nin:A:keep:N4:key0\nin:C:keep:N4:key1\nready:A:N4\nready:C:N4\n");
        p.app.surface_modules.push(("N4".into(), Module::N4Pro, true));
        p.app.surface_shown_panel = p.app.surface_panel("N4");
        p.app.save_surface_config();
        p.app.surface_window_cut(WindowCut::Carousel { serial: "N4".into(), knob: Some("knob0".into()), list: vec!["C".into()] });
        p.app.surface_cut_answer(CutAnswer::OnlyTheChange);
        assert_eq!(p.app.surface_cut_allowed, None, "pass {pass}: allowed for that change only");
        p.app.save_surface_config();
        let mut p = Panel::new(&file, "layerkey:P1:key0:A\nback:A:U1:key4\nin:A:layerkey:P1:key0:A/B\nin:A/B:keep:P1:key1\nready:A/B\n");
        p.app.save_surface_config();
        let reached = |p: &Panel| {
            let hub = p.app.surface_panel("P1");
            p.app.surface_config.reachable("A/B", &|m| p.app.surface_panel(m) == hub)
        };
        assert!(reached(&p), "pass {pass}: A/B reached while U1 counts as the MasterHub's");
        p.events.send(SurfaceEvent::Appeared { serial: "U1".into(), module: Module::StreonorS6, software_ok: true }).unwrap();
        p.frame();
        assert!(!reached(&p), "pass {pass}: and no longer once it is a panel of its own, no line changed");
        p.app.save_surface_config();
    }
}

/// A module that comes is known to the layout by its kind: the layout says the same panel for it
/// as the front-end, also for a Streonor and an N4 Pro whose lines name no device, and after it
/// went. For every kind; twice.
#[test]
fn a_module_that_comes_is_known_to_the_layout_by_its_kind() {
    use sdr_remote_logic::panel_frame::{event, PanelEvent};
    let file = settings_file();
    let mut p = Panel::new(&file, "layerkey:S6:button0:A\nlayerkey:N4:key9:B\nlayerkey:P1:key3:C\n");
    for pass in 0..2 {
        for (serial, module) in [("S6", Module::StreonorS6), ("N4", Module::N4Pro), ("P1", Module::Keypad), ("K1", Module::Knob)] {
            event(&mut p.app, PanelEvent::Appeared { serial: serial.into(), module, software_ok: true });
            let front = p.app.surface_panel(serial);
            assert_eq!(p.app.surface_config.panel_by_lines(serial).as_deref(), Some(front.as_str()), "pass {pass}: {serial}");
            event(&mut p.app, PanelEvent::Gone { serial: serial.into() });
            assert_eq!(p.app.surface_config.panel_by_lines(serial).as_deref(), Some(front.as_str()), "pass {pass}: {serial} after it went");
        }
    }
}

/// While a layer with a meter on its strip is set up, a zone still to be chosen shows its choice
/// over the strip, not cleared under the meter, and a tap on it chooses it and moves no meter's view
/// (the base has a meter too); once the layer is ready its zones are cleared for the meter. Twice.
#[test]
fn a_zone_to_choose_shows_over_a_meter_strip() {
    let file = settings_file();
    let mut lines = "layerkey:N4:key4:menu\nin:menu:n4pro:N4:strip0:rx1_meter\nn4pro:N4:key0:rx1_audio\nn4pro:N4:strip3:rx1_meter\n".to_string();
    for zone in 0..3 {
        lines += &format!("n4pro:N4:strip{zone}:rx1_audio\n");
    }
    let mut p = Panel::new(&file, &lines);
    p.app.surface_modules.push(("N4".into(), Module::N4Pro, true));
    let panel = p.app.surface_panel("N4");
    let cleared = |p: &mut Panel| -> Vec<bool> { (10..14).map(|k| p.screen("N4", k).strip == Some(Strip::Clear)).collect() };
    for pass in 0..2 {
        p.app.surface_config.ready.retain(|r| r.layer != "menu");
        p.app.surface_set_layer(&panel, None, "");
        p.press("N4", "key4");
        assert!(!p.app.surface_config.ready.iter().any(|r| r.layer == "menu"), "pass {pass}: set up");
        assert_eq!(cleared(&mut p), [false; 4], "pass {pass}: every zone to choose is in sight");
        let views = |p: &Panel| [None, Some("menu")].map(|l| [0, 3].map(|z| p.app.surface_config.view_of("N4", &format!("strip{z}"), l)));
        let before = views(&p);
        for zone in 0..4 {
            let choice = |p: &Panel| p.app.surface_setup_choice.get(&("N4".to_string(), format!("strip{zone}"))).copied();
            let was = choice(&p);
            p.press("N4", &format!("strip{zone}"));
            assert_eq!(cleared(&mut p)[zone], false, "pass {pass}: strip{zone} chosen, still in sight while set up");
            if zone > 0 {
                assert_ne!(choice(&p), was, "pass {pass}: strip{zone}'s tap chose it");
            }
            assert_eq!(views(&p), before, "pass {pass}: strip{zone}'s tap moved no meter");
        }
        // Saved (the tab does that): the layer is ready.
        assert!(p.app.surface_config.set_ready("menu", &|m| m == "N4"));
        p.app.surface_set_layer(&panel, Some("menu".into()), "");
        assert_eq!(cleared(&mut p), [true; 4], "pass {pass}: saved, the zones cleared for the meter");
    }
}

/// RX1's spectrum is asked for while its window wants it or a meter shows it, by one wish: the
/// window closed while the strip shows it keeps it, the strip's layer left while the window is open
/// keeps it, both gone stops it, and so does the panel going; nothing is asked when neither ever
/// wanted it, nor for a meter on its S reading. The window's wish alone is saved. Twice.
#[test]
fn the_spectrum_comes_for_the_window_or_for_a_strip() {
    use sdr_remote_surface::mapping::View;
    let file = settings_file();
    let mut p = Panel::new(&file, "layerkey:N4:key0:S\nready:S\nin:S:n4pro:N4:strip2:rx1_meter\n");
    let asked = |p: &mut Panel| -> Vec<String> { p.sent().into_iter().filter(|c| c.starts_with("EnableSpectrum")).collect() };
    let n4 = |on: bool| SurfaceEvent::Appeared { serial: "N4".into(), module: Module::N4Pro, software_ok: on };
    p.frame();
    assert_eq!(asked(&mut p), Vec::<String>::new(), "neither wants it");
    for (pass, view) in [View::Spectrum, View::Waterfall].into_iter().enumerate() {
        p.app.surface_config.set_view(Some("S"), "N4", "strip2", view);
        p.events.send(n4(true)).unwrap();
        p.frame();
        let panel = p.app.surface_panel("N4");
        assert_eq!(asked(&mut p), Vec::<String>::new(), "pass {pass}: in the base the strip is its own");
        p.press("N4", "key0");
        assert_eq!(p.app.surface_layer_of_panel(&panel).as_deref(), Some("S"));
        assert_eq!(asked(&mut p), ["EnableSpectrum(true)"], "pass {pass}: the strip shows it");
        // The window opens and closes while the strip shows it: the stream stays.
        p.app.spectrum_enabled = true;
        p.frame();
        p.app.close_rx1_popout();
        p.frame();
        assert_eq!(asked(&mut p), Vec::<String>::new(), "pass {pass}: the window closed, the strip keeps it");
        assert!(!p.app.spectrum_enabled, "pass {pass}: the window's wish is its own");
        // The same with the window joined to RX2's, closed by its X.
        p.app.spectrum_enabled = true;
        p.frame();
        p.app.close_joined_popout();
        p.frame();
        assert_eq!(asked(&mut p), Vec::<String>::new(), "pass {pass}: the joined window closed, the strip keeps it");
        assert!(!p.app.spectrum_enabled, "pass {pass}: the joined window's wish is its own");
        // The window open, the strip's layer left: the stream stays; the window closed too: it stops.
        p.app.spectrum_enabled = true;
        p.app.surface_set_layer(&panel, None, "");
        p.frame();
        assert_eq!(asked(&mut p), Vec::<String>::new(), "pass {pass}: the window keeps it");
        p.app.spectrum_enabled = false;
        p.frame();
        assert_eq!(asked(&mut p), ["EnableSpectrum(false)"], "pass {pass}: neither");
        // The panel goes while its strip shows it.
        p.app.surface_set_layer(&panel, Some("S".into()), "");
        p.frame();
        assert_eq!(asked(&mut p), ["EnableSpectrum(true)"], "pass {pass}");
        p.events.send(SurfaceEvent::Gone { serial: "N4".into() }).unwrap();
        p.frame();
        assert_eq!(asked(&mut p), ["EnableSpectrum(false)"], "pass {pass}: the panel went");
        // The S reading wants no spectrum.
        p.app.surface_config.set_view(Some("S"), "N4", "strip2", View::SMeter);
        p.events.send(n4(true)).unwrap();
        p.frame();
        p.app.surface_set_layer(&panel, Some("S".into()), "");
        p.frame();
        assert_eq!(asked(&mut p), Vec::<String>::new(), "pass {pass}: the S reading");
        p.app.surface_set_layer(&panel, None, "");
        p.events.send(SurfaceEvent::Gone { serial: "N4".into() }).unwrap();
        p.frame();
    }
}

/// RX2's spectrum is asked for by one wish as RX1's: its window, or an RX2 meter on a key that shows
/// its spectrum. The window's chip and its close only change the wish, also the X of the window
/// joined with RX1's; a key going to the S reading
/// stops it, back to the spectrum asks again; an RX2 that is gone stops it and the meter is not
/// available; the window's wish alone is saved. Twice.
#[test]
fn the_rx2_spectrum_comes_for_its_window_or_a_meter() {
    use sdr_remote_surface::mapping::View;
    let file = settings_file();
    let mut p = Panel::new(&file, "masterhub:P1:key2:rx2_meter\n");
    let asked = |p: &mut Panel| -> Vec<String> { p.sent().into_iter().filter(|c| c.starts_with("EnableRx2Spectrum")).collect() };
    assert_eq!(asked(&mut p), Vec::<String>::new(), "on its S reading: none");
    for pass in 0..2 {
        // S reading -> the curved scale: no spectrum; -> spectrum: asked.
        p.press("P1", "key2");
        assert_eq!(p.app.surface_config.view_of("P1", "key2", None), Some(View::Analog), "pass {pass}");
        assert_eq!(asked(&mut p), Vec::<String>::new(), "pass {pass}: the curved scale wants none");
        p.press("P1", "key2");
        assert_eq!(p.app.surface_config.view_of("P1", "key2", None), Some(View::Spectrum), "pass {pass}");
        assert_eq!(asked(&mut p), ["EnableRx2Spectrum(true)"], "pass {pass}: the key shows it");
        // The window opens and closes: the key keeps it.
        p.app.rx2_spectrum_enabled = true;
        p.frame();
        p.app.close_rx2_popout();
        p.frame();
        assert_eq!(asked(&mut p), Vec::<String>::new(), "pass {pass}: the window closed, the key keeps it");
        assert!(!p.app.rx2_spectrum_enabled, "pass {pass}: the window's wish is its own");
        // The joined window (RX1 and RX2) closed by its X: RX2's stays for the key, RX1's, which
        // nothing else wants, stops.
        (p.app.spectrum_enabled, p.app.rx2_spectrum_enabled) = (true, true);
        p.frame();
        let rx1 = p.sent().into_iter().filter(|c| c.starts_with("EnableSpectrum")).count();
        assert_eq!(rx1, 1, "pass {pass}: RX1's asked for the window");
        p.app.close_joined_popout();
        p.frame();
        let sent = p.sent();
        assert_eq!(sent.iter().filter(|c| c.starts_with("EnableRx2Spectrum")).count(), 0, "pass {pass}: the key keeps RX2's");
        assert_eq!(sent.iter().filter(|c| c.starts_with("EnableSpectrum")).cloned().collect::<Vec<_>>(), ["EnableSpectrum(false)"], "pass {pass}: RX1's stops");
        assert!(!p.app.spectrum_enabled && !p.app.rx2_spectrum_enabled, "pass {pass}: both windows' wishes gone");
        // Waterfall, both: still asked; then the S reading: no longer.
        p.press("P1", "key2");
        p.press("P1", "key2");
        assert_eq!(asked(&mut p), Vec::<String>::new(), "pass {pass}: waterfall and both keep it");
        p.press("P1", "key2");
        assert_eq!(p.app.surface_config.view_of("P1", "key2", None), Some(View::SMeter), "pass {pass}: round");
        assert_eq!(asked(&mut p), ["EnableRx2Spectrum(false)"], "pass {pass}: the S reading");
        // Back to the spectrum, past the curved scale, then RX2 gone: no longer asked, the key says
        // it is not there.
        p.press("P1", "key2");
        assert_eq!(asked(&mut p), Vec::<String>::new(), "pass {pass}: the curved scale");
        p.press("P1", "key2");
        assert_eq!(asked(&mut p), ["EnableRx2Spectrum(true)"], "pass {pass}");
        p.app.rx2_present = false;
        p.frame();
        assert_eq!(asked(&mut p), ["EnableRx2Spectrum(false)"], "pass {pass}: RX2 gone");
        assert!(p.screen("P1", 2).meter.is_none(), "pass {pass}: not available");
        p.app.rx2_present = true;
        p.frame();
        assert_eq!(asked(&mut p), ["EnableRx2Spectrum(true)"], "pass {pass}: back");
        // Round to the S reading for the next pass.
        for _ in 0..3 {
            p.press("P1", "key2");
        }
        assert_eq!(asked(&mut p), ["EnableRx2Spectrum(false)"], "pass {pass}");
    }
}

/// The tests above ask through their own frame (`Panel::frame`); the app asks in `update`, once a
/// frame for RX1 and for RX2, after the panels' events (which change what a meter shows) and before
/// the wizard, which ends the frame early; nothing else sends either. Read from the source, as that
/// frame cannot run here.
#[test]
fn the_frame_asks_for_the_spectrum_once_after_the_panels() {
    let src = include_str!("update.rs").replace("\r\n", "\n");
    let at = |s: &str| src.find(s).unwrap_or_else(|| panic!("{s}"));
    for rx in ["rx1", "rx2"] {
        let ask = format!("        self.sync_{rx}_spectrum_ask();\n");
        assert_eq!(src.matches(&format!("sync_{rx}_spectrum_ask()")).count(), 1, "one ask for {rx} in update.rs");
        assert!(at("        self.process_surface_events(ctx);\n") < at(&ask), "{rx} after the panels' events");
        assert!(at(&ask) < at("        if self.wizard_state.is_some() {\n"), "{rx} before the wizard");
    }
    // And no other place sends it: the window's buttons only change the wish.
    for (name, src) in [("app_state.rs", include_str!("app_state.rs")), ("arranger.rs", include_str!("arranger.rs")), ("popouts.rs", include_str!("popouts.rs")), ("sync_state.rs", include_str!("sync_state.rs")), ("update.rs", include_str!("update.rs"))] {
        assert_eq!(src.matches("Command::EnableRx2Spectrum(").count() + src.matches("Command::EnableSpectrum(").count(), 0, "{name}");
    }
    let one = include_str!("spectrum_content.rs");
    assert_eq!((one.matches("Command::EnableSpectrum(").count(), one.matches("Command::EnableRx2Spectrum(").count()), (1, 1));
}

/// A strip with RX1's spectrum or waterfall: the levels of the desktop's scale, a waterfall row per
/// new spectrum (not per frame), always as many rows as the waterfall shows, the passband where
/// the filter is round the radio's frequency (also with the window never drawn, so its smoothed
/// frequency still 0) and following a retune, and the desktop's fill; "no spectrum" once none came this session (the waterfall
/// keeps its rows), and a new session starts the waterfall empty. Twice.
#[test]
fn a_strip_shows_the_spectrum_and_its_waterfall() {
    use super::channel_spectrum::{ChannelId, SpectrumSnapshot};
    use sdr_remote_logic::panel_spectrum::{COLUMNS, NO_SPECTRUM};
    use sdr_remote_surface::n4pro::STRIP_SCREEN;
    use sdr_remote_surface::screen::{MeterView, ViewKind, WATERFALL_ROWS};
    let file = settings_file();
    let mut p = Panel::new(&file, "n4pro:N4:strip0:rx1_meter\nview:N4:strip0:spectrum\nlayerkey:N4:key0:W\nin:W:n4pro:N4:strip0:rx1_meter\nin:W:view:N4:strip0:waterfall\nready:W\n");
    p.app.surface_modules.push(("N4".into(), Module::N4Pro, true));
    let panel = p.app.surface_panel("N4");
    (p.app.spectrum_ref_db, p.app.spectrum_range_db, p.app.waterfall_contrast, p.app.spectrum_fill_percent) = (-40.0, 100.0, 1.0, 30);
    (p.app.frequency_hz, p.app.filter_low_hz, p.app.filter_high_hz) = (14_200_000, 100, 2_800);
    assert_eq!(p.app.smooth_vfo_hz, 0.0, "the window never drawn");
    let picture = |p: &mut Panel| -> MeterView {
        match p.screen("N4", STRIP_SCREEN).strip {
            Some(Strip::View { view, .. }) => view,
            other => panic!("no meter: {other:?}"),
        }
    };
    // Half the bins at the top of the scale, half at its bottom; 48 kHz round the VFO.
    let packed = |db: f32| ((db - sdr_remote_core::SPECTRUM_PACK_FLOOR_DB) / sdr_remote_core::SPECTRUM_PACK_RANGE_DB * sdr_remote_core::SPECTRUM_PACK_MAX).round() as u16;
    let mut sequence = 0u16;
    let mut new_spectrum = |p: &mut Panel| {
        sequence += 1;
        let bins = [vec![packed(-140.0); 1000], vec![packed(-40.0); 1000]].concat();
        p.app.rx1_spectrum.ingest(SpectrumSnapshot { channel: ChannelId::Rx1, bins, center_hz: 14_200_000, span_hz: 48_000, sequence });
    };
    for pass in 0..2 {
        p.app.surface_set_layer(&panel, None, "");
        new_spectrum(&mut p);
        let pic = picture(&mut p);
        let ViewKind::Spectrum(levels) = &pic.kind else { panic!("a line") };
        assert_eq!(levels.len(), COLUMNS);
        assert_eq!((levels[0], levels[COLUMNS / 2 - 1], levels[COLUMNS / 2], levels[COLUMNS - 1]), (0, 0, 255, 255), "pass {pass}");
        assert_eq!((pic.title.as_str(), pic.note.clone(), pic.palette.len(), pic.fill), ("RX1", None, 256, 0.3));
        let (lo, hi) = pic.band.expect("the passband");
        assert!((lo - (0.5 + 100.0 / 48_000.0)).abs() < 1e-4 && (hi - (0.5 + 2_800.0 / 48_000.0)).abs() < 1e-4, "pass {pass}: {lo} {hi}");
        // Tuned a quarter of the width up, before the next spectrum: the passband goes along.
        p.app.frequency_hz = 14_212_000;
        let (lo, _) = picture(&mut p).band.expect("the passband");
        assert!((lo - (0.75 + 100.0 / 48_000.0)).abs() < 1e-4, "pass {pass}: after the retune {lo}");
        p.app.frequency_hz = 14_200_000;
        let (r, g, b) = sdr_remote_core::spectrum_colour::level_colour(1.0);
        assert_eq!(pic.palette[255], [r, g, b], "the desktop's colours");
        // The grid on the window the rows cover and the scale they are drawn on.
        let grid = sdr_remote_surface::screen::Grid { start_hz: 14_176_000.0, span_hz: 48_000.0, ref_db: -40.0, range_db: 100.0 };
        assert_eq!(pic.grid, Some(grid), "pass {pass}");
        p.app.spectrum_ref_db = -30.0;
        assert_eq!(picture(&mut p).grid.map(|g| g.ref_db), Some(-30.0), "pass {pass}: the scale as it is now");
        p.app.spectrum_ref_db = -40.0;
        // The waterfall: one row per two spectra, however many frames; always all its rows.
        p.app.surface_set_layer(&panel, Some("W".into()), "");
        let came = |p: &mut Panel| match picture(p).kind {
            ViewKind::Waterfall(rows) => {
                assert_eq!(rows.len(), WATERFALL_ROWS);
                rows.iter().filter(|r| !r.is_empty()).count()
            }
            other => panic!("a waterfall: {other:?}"),
        };
        let before = came(&mut p);
        p.frame();
        p.frame();
        assert_eq!(came(&mut p), before, "pass {pass}: no new spectrum, no new row");
        // Each spectrum seen by the screen: the first or the second of a pair makes the row.
        let mut seen = Vec::new();
        for _ in 0..sdr_remote_logic::panel_spectrum::SPECTRA_PER_ROW {
            new_spectrum(&mut p);
            seen.push(came(&mut p));
        }
        assert_eq!(came(&mut p), before + 1, "pass {pass}: two new spectra, a new row ({seen:?})");
        // None this session: it says so, the waterfall keeping its rows, the line none.
        p.app.rx1_spectrum.new_session();
        let stale = picture(&mut p);
        assert_eq!((stale.note.as_deref(), came(&mut p)), (Some(NO_SPECTRUM), before + 1), "pass {pass}");
        p.app.surface_set_layer(&panel, None, "");
        assert_eq!(picture(&mut p).kind, ViewKind::Spectrum(Vec::new()), "pass {pass}: no old line");
        // A new session: the waterfall starts empty.
        p.app.surface_memory.new_session();
        p.app.surface_set_layer(&panel, Some("W".into()), "");
        assert_eq!(came(&mut p), 0, "pass {pass}: a new session");
    }
}

/// A press on a meter goes round its views, kept per control and per layer in the file: an RX1
/// meter from its S reading through spectrum, waterfall and both; a VRX meter without the S reading;
/// the dial's press as a key. A knob turned just now does not show over it, and a meter whose
/// receiver is not there is a key saying so. Twice, without starting again.
#[test]
fn a_press_on_a_meter_goes_round_its_views() {
    use sdr_remote_surface::mapping::View;
    use sdr_remote_surface::screen::ViewKind;
    let file = settings_file();
    let mut p = Panel::new(&file, "option:layered_displays:1\nmasterhub:P1:key0:rx1_meter\nmasterhub:P1:key1:vrx1_meter\nmasterhub:D1:dialpress:rx1_meter\nmasterhub:K1:knob0:rx1_volume\ndisplay:K1:knob0:P1:key0\nlayerkey:P1:key5:L\nready:L\nin:L:masterhub:P1:key0:rx1_meter\n");
    p.app.vrx1_high_res_spectrum = true;
    let kind = |p: &mut Panel, k: u8| match p.screen("P1", k).meter.map(|m| m.kind) {
        Some(ViewKind::Meter(_)) => "smeter",
        Some(ViewKind::Analog(_)) => "analog",
        Some(ViewKind::Spectrum(_)) => "spectrum",
        Some(ViewKind::Waterfall(_)) => "waterfall",
        Some(ViewKind::Both(..)) => "both",
        None => "none",
    };
    let panel = p.app.surface_panel("P1");
    for pass in 0..2 {
        p.app.surface_set_layer(&panel, None, "");
        let mut seen = vec![kind(&mut p, 0)];
        for _ in 0..5 {
            p.press("P1", "key0");
            seen.push(kind(&mut p, 0));
        }
        assert_eq!(seen, ["smeter", "analog", "spectrum", "waterfall", "both", "smeter"], "pass {pass}: RX1");
        let mut seen = vec![kind(&mut p, 1)];
        for _ in 0..3 {
            p.press("P1", "key1");
            seen.push(kind(&mut p, 1));
        }
        assert_eq!(seen, ["spectrum", "waterfall", "both", "spectrum"], "pass {pass}: a VRX without its S reading");
        // The dial's press: its own view, apart from the key's.
        p.press("D1", "dialpress");
        assert_eq!((p.app.surface_config.view_of("D1", "dialpress", None), p.app.surface_config.view_of("P1", "key0", None)), (Some(View::Analog), Some(View::SMeter)), "pass {pass}");
        assert!(matches!(p.screen("D1", 0).meter.map(|m| m.kind), Some(ViewKind::Analog(_))), "pass {pass}: the dial shows the curved scale");
        for _ in 0..4 {
            p.press("D1", "dialpress");
        }
        // Per layer: in L the key starts on its S reading, and what it shows there stays there.
        p.press("P1", "key5");
        assert_eq!(p.app.surface_layer_of_panel(&panel).as_deref(), Some("L"));
        p.press("P1", "key0");
        assert_eq!(kind(&mut p, 0), "analog", "pass {pass}: in L");
        p.app.surface_set_layer(&panel, None, "");
        assert_eq!(kind(&mut p, 0), "smeter", "pass {pass}: the base as it was");
        p.app.surface_set_layer(&panel, Some("L".into()), "");
        for _ in 0..4 {
            p.press("P1", "key0");
        }
        p.app.surface_set_layer(&panel, None, "");
        // Saved: read back, the same.
        assert_eq!(SurfaceConfig::parse(&p.app.surface_config.to_text()).0, p.app.surface_config, "pass {pass}");
        // A knob turned just now does not show over the meter.
        p.turn("knob0", 1);
        assert_eq!(kind(&mut p, 0), "smeter", "pass {pass}: the knob not over it");
        // The VRX's own spectrum off: not available.
        p.app.vrx1_high_res_spectrum = false;
        assert_eq!(p.screen("P1", 1).meter.and_then(|m| m.note), Some(p.app.not_available_text()), "pass {pass}");
        p.app.vrx1_high_res_spectrum = true;
        // The SDR not there: the key says so, and a press does nothing.
        p.app.thetis_configured = false;
        assert_eq!(kind(&mut p, 0), "none", "pass {pass}");
        p.press("P1", "key0");
        p.app.thetis_configured = true;
        assert_eq!(kind(&mut p, 0), "smeter", "pass {pass}: the press did nothing");
        p.sent();
    }
}

/// A Yaesu's meter on a key and on the strip: its S reading as its window shows it (the radio's raw
/// value as dBm, `yaesu_raw_to_dbm`), with its held peak, under the radio's name; a press goes
/// between the bar and the curved scale only, for a Yaesu sends no spectrum. The SDR transmitting
/// does not change it, the other slot's reading neither. Not heard yet in a session it reads
/// nothing; not there, the key says so. Twice, with a new session between.
#[test]
fn a_yaesu_meter_shows_its_s_reading() {
    use sdr_remote_core::s_meter::{scale, text, yaesu_raw_to_dbm};
    use sdr_remote_surface::n4pro::STRIP_SCREEN;
    use sdr_remote_surface::screen::{BarMeter, ViewKind};
    let file = settings_file();
    let mut p = Panel::new(&file, "masterhub:P1:key0:radio1_meter\nmasterhub:P1:key1:radio2_meter\nn4pro:N4:strip1:radio1_meter\n");
    p.app.surface_modules.push(("N4".into(), Module::N4Pro, true));
    let mut state = sdr_remote_logic::state::RadioState::default();
    (state.connected, state.radios_known, state.thetis_configured) = (true, true, true);
    (state.yaesu_connected, state.yaesu2_connected) = (true, true);
    let (state_tx, state_rx) = tokio::sync::watch::channel(state.clone());
    p.app.state_rx = state_rx;
    let at = |raw: u16| (scale::share_of_dbm(yaesu_raw_to_dbm(raw)) * 100.0).round() / 100.0;
    let bar = |p: &mut Panel, key: u8| -> BarMeter {
        match p.screen("P1", key).meter.map(|m| m.kind) {
            Some(ViewKind::Meter(m)) => m,
            other => panic!("no bar: {other:?}"),
        }
    };
    let kind = |p: &mut Panel, key: u8| match p.screen("P1", key).meter.map(|m| m.kind) {
        Some(ViewKind::Meter(_)) => "smeter",
        Some(ViewKind::Analog(_)) => "analog",
        Some(_) => "spectrum",
        None => "none",
    };
    for session in 1..=2u64 {
        state.session_generation = session;
        (state.yaesu_heard, state.yaesu2_heard, state.yaesu_smeter, state.yaesu2_smeter) = (false, false, 120, 40);
        state_tx.send(state.clone()).unwrap();
        p.app.sync_state();
        // A new session starts the windows' peaks over, as the panels' (session 2 begins below
        // the 200 the last one held).
        assert_eq!((p.app.yaesu_smeter_peak, p.app.yaesu2_smeter_peak), (120, 40), "session {session}: the windows' peaks begin again");
        p.app.surface_memory.new_session();
        let m = bar(&mut p, 0);
        assert_eq!((m.text.as_str(), m.share, m.peak), ("", 0.0, None), "session {session}: not heard yet");
        (state.yaesu_heard, state.yaesu2_heard) = (true, true);
        state_tx.send(state.clone()).unwrap();
        p.app.sync_state();
        let m = bar(&mut p, 0);
        assert_eq!((m.title.clone(), m.text.clone(), m.share), (p.app.radio_named("Radio1"), text(yaesu_raw_to_dbm(120)), at(120)), "session {session}");
        let m2 = bar(&mut p, 1);
        assert_eq!((m2.title.clone(), m2.share), (p.app.radio_named("Radio2"), at(40)), "session {session}: its own slot");
        match p.screen("N4", STRIP_SCREEN).strip {
            Some(Strip::View { view: MeterView { kind: ViewKind::Meter(m), .. }, .. }) => assert_eq!(m.share, at(120), "session {session}: the strip"),
            other => panic!("no strip meter: {other:?}"),
        }
        // The peak held after a drop, on both.
        (state.yaesu_smeter, state.yaesu2_smeter) = (200, 160);
        state_tx.send(state.clone()).unwrap();
        p.app.sync_state();
        assert_eq!(bar(&mut p, 0).share, at(200), "session {session}");
        (state.yaesu_smeter, state.yaesu2_smeter) = (120, 40);
        state_tx.send(state.clone()).unwrap();
        p.app.sync_state();
        let m = bar(&mut p, 0);
        assert_eq!((m.share, m.peak), (at(120), Some(at(200))), "session {session}: the peak held");
        // Each Yaesu's window holds its own peak over its drop, with the same step.
        assert_eq!((p.app.yaesu_smeter_peak, p.app.yaesu2_smeter_peak), (200, 160), "session {session}: the windows' peaks");
        // The SDR transmitting: still the Yaesu's own reading and peak.
        p.app.smeter_tx = true;
        let m = bar(&mut p, 0);
        assert_eq!((m.text.clone(), m.share, m.peak), (text(yaesu_raw_to_dbm(120)), at(120), Some(at(200))), "session {session}: not the SDR's TX");
        p.app.smeter_tx = false;
        // A press: the curved scale and back, no spectrum.
        let mut seen = vec![kind(&mut p, 0)];
        for _ in 0..3 {
            p.press("P1", "key0");
            seen.push(kind(&mut p, 0));
        }
        assert_eq!(seen, ["smeter", "analog", "smeter", "analog"], "session {session}");
        p.press("P1", "key0");
        // Not there: the key says so.
        state.yaesu_connected = false;
        state_tx.send(state.clone()).unwrap();
        p.app.sync_state();
        assert_eq!(kind(&mut p, 0), "none", "session {session}: not there");
        assert_eq!(kind(&mut p, 1), "smeter", "session {session}: the other is");
        state.yaesu_connected = true;
        state_tx.send(state.clone()).unwrap();
        p.app.sync_state();
        p.sent();
    }
}

/// RX2's peak needle on the desktop holds as RX1's and as the panels hold RX2's: it holds over a
/// weaker reading and is cleared while the SDR transmits (`smeter_tx`, or `other_tx`), so no
/// reading of the transmission is held after it. Twice, with a new session between, which starts
/// both needles over (the last session ends on a peak above the next one's first reading), and
/// with them the VRX channels'.
#[test]
fn the_rx2_peak_holds_as_rx1_s_and_is_cleared_while_the_sdr_transmits() {
    use sdr_remote_logic::state::SMETER_NO_DATA_DBM;
    let file = settings_file();
    let mut p = Panel::new(&file, "");
    let mut state = sdr_remote_logic::state::RadioState::default();
    (state.connected, state.radios_known, state.thetis_configured) = (true, true, true);
    let (state_tx, state_rx) = tokio::sync::watch::channel(state.clone());
    p.app.state_rx = state_rx;
    let mut step = |p: &mut Panel, state: &sdr_remote_logic::state::RadioState| {
        state_tx.send(state.clone()).unwrap();
        p.app.sync_state();
        (p.app.rx2_smeter_peak, p.app.smeter_peak)
    };
    for session in 1..=2u64 {
        state.session_generation = session;
        (state.smeter, state.smeter_rx2, state.smeter_tx, state.other_tx) = (-70.0, -60.0, false, false);
        assert_eq!(step(&mut p, &state), (-60.0, -70.0), "session {session}");
        (state.smeter, state.smeter_rx2) = (-90.0, -95.0);
        assert_eq!(step(&mut p, &state), (-60.0, -70.0), "session {session}: both held");
        for (own, other) in [(true, false), (false, true)] {
            (state.smeter_tx, state.other_tx, state.smeter, state.smeter_rx2) = (own, other, 50.0, 40.0);
            assert_eq!(step(&mut p, &state), (SMETER_NO_DATA_DBM, SMETER_NO_DATA_DBM), "session {session}, own {own}: both cleared");
            (state.smeter_tx, state.other_tx, state.smeter, state.smeter_rx2) = (false, false, -90.0, -95.0);
            assert_eq!(step(&mut p, &state), (-95.0, -90.0), "session {session}, own {own}: the first signal after it");
        }
        (state.smeter, state.smeter_rx2) = (-30.0, -20.0);
        assert_eq!(step(&mut p, &state), (-20.0, -30.0), "session {session}: a strong one to end on");
    }
    // The VRX channels start over in the same place as the rest.
    let sync = include_str!("sync_state.rs").replace("\r\n", "\n");
    let over = &sync[sync.find("    fn start_the_peaks_over(&mut self) {").unwrap()..];
    let over = &over[..over.find("\n    }\n").unwrap()];
    for needle in ["self.smeter_peak, self.smeter_peak_time", "self.rx2_smeter_peak, self.rx2_smeter_peak_time", "self.yaesu_smeter_peak, self.yaesu_smeter_peak_time", "self.yaesu2_smeter_peak, self.yaesu2_smeter_peak_time"] {
        assert_eq!(over.matches(needle).count(), 1, "{needle}");
    }
    assert_eq!(sync.matches("self.start_the_peaks_over();").count(), 1, "called in the one block of a new session");
    let block = &sync[sync.find("self.start_the_peaks_over();").unwrap()..];
    let block = &block[..block.find("self.vrx_state_sync_pending = true;").expect("the same block")];
    assert_eq!(block.replace(char::is_whitespace, "").matches("forspectrumin[&mutself.rx1_spectrum,&mutself.rx2_spectrum,&mutself.vrx1_spectrum,&mutself.vrx2_spectrum]{spectrum.new_session();}").count(), 1, "the VRX channels there too, in their own new session");
}

/// A tap anywhere on a strip that shows a meter goes to that meter, but on the zone of a carousel
/// that is on; while a layer is set up a zone is chosen, as always. Twice.
#[test]
fn a_tap_on_the_strip_goes_to_its_meter() {
    use sdr_remote_surface::mapping::View;
    let file = settings_file();
    let mut p = Panel::new(&file, "n4pro:N4:strip1:rx1_meter\nn4pro:N4:strip2:rx1_audio\nlayerkey:N4:key4:A\nready:A\ncarousel:n4pro:N4:knob3:on:A:base\n");
    p.app.surface_modules.push(("N4".into(), Module::N4Pro, true));
    let panel = p.app.surface_panel("N4");
    let view = |p: &Panel| p.app.surface_config.view_of("N4", "strip1", None);
    for pass in 0..2 {
        p.app.surface_set_layer(&panel, None, "");
        let audio = p.app.rx1_enabled;
        p.press("N4", "strip2");
        assert_eq!((view(&p), p.app.rx1_enabled), (Some(View::Spectrum), audio), "pass {pass}: strip2 under the meter goes to it");
        p.press("N4", "strip0");
        assert_eq!(view(&p), Some(View::Waterfall), "pass {pass}: and strip0");
        // The carousel's zone: its own.
        p.press("N4", "strip3");
        assert_eq!(view(&p), Some(View::Waterfall), "pass {pass}: not the carousel's zone");
        for _ in 0..2 {
            p.press("N4", "strip1");
        }
        assert_eq!(view(&p), Some(View::SMeter), "pass {pass}: round");
        // Its receiver not there: the zones are their own again, the meter's saying so, as a key.
        p.app.thetis_configured = false;
        assert_eq!(p.screen("N4", sdr_remote_surface::n4pro::STRIP_SCREEN), ScreenContent::blank(), "pass {pass}: no meter over the strip");
        assert_eq!(p.screen("N4", 11).title, p.app.not_available_text(), "pass {pass}: its zone says so");
        p.press("N4", "strip2");
        assert_eq!(view(&p), Some(View::SMeter), "pass {pass}: a tap does not go to it");
        p.app.thetis_configured = true;
        p.sent();
    }
}

/// A module that goes takes the layer whose key it had and the group whose key it had along, in
/// the frame (`panel_frame`); put back, it starts on its base. Twice.
#[test]
fn a_module_that_goes_takes_its_layer_and_its_group_along() {
    let file = settings_file();
    let mut p = Panel::new(&file, "layerkey:P1:key0:menu\nready:menu\ngroup:Vol:P1:key1\nmember:Vol:K1:knob0:P1:key5:rx1_volume\n");
    let panel = p.app.surface_panel("P1");
    for pass in 0..2 {
        p.press("P1", "key1");
        assert!(p.app.surface_groups_on.is_on("Vol"), "pass {pass}: the group on");
        p.app.surface_set_layer(&panel, Some("menu".into()), "");
        p.frame();
        assert_eq!(p.app.surface_layer_of_panel(&panel).as_deref(), Some("menu"), "pass {pass}: its key is here");
        p.events.send(SurfaceEvent::Gone { serial: "P1".into() }).unwrap();
        p.frame();
        assert_eq!(p.app.surface_layer_of_panel(&panel), None, "pass {pass}: its key went with the module");
        assert!(!p.app.surface_groups_on.is_on("Vol"), "pass {pass}: and the group's key");
        p.events.send(SurfaceEvent::Appeared { serial: "P1".into(), module: Module::Keypad, software_ok: true }).unwrap();
        p.frame();
        assert_eq!(p.app.surface_layer_of_panel(&panel), None, "pass {pass}: back on its base");
        p.sent();
    }
}

/// What runs out by itself, every frame (`panel_frame::before_events`): a tune asked for on a panel
/// once the tuner answers or after its time, and an Amplitec key in use once it no longer holds,
/// for good. Twice.
#[test]
fn what_runs_out_by_itself_in_a_frame() {
    let file = settings_file();
    let mut p = Panel::new(&file, "");
    for pass in 0..2 {
        // A tune asked for.
        p.app.tuner_state = 0;
        p.app.surface_tune_asked_at = Some(Instant::now());
        p.frame();
        assert!(p.app.surface_tune_asked_at.is_some(), "pass {pass}: waits for the tuner");
        p.app.tuner_state = 1;
        p.frame();
        assert!(p.app.surface_tune_asked_at.is_none(), "pass {pass}: the tuner tunes");
        p.app.tuner_state = 0;
        p.app.surface_tune_asked_at = Instant::now().checked_sub(sdr_remote_logic::radio_state::TUNE_ASKED_FOR + Duration::from_millis(10));
        assert!(p.app.surface_tune_asked_at.is_some());
        p.frame();
        assert!(p.app.surface_tune_asked_at.is_none(), "pass {pass}: never answered, it lapses");
        // An Amplitec key in use on each port: it holds while the other port stays on it.
        (p.app.amplitec_switch_a, p.app.amplitec_switch_b) = (1, 3);
        p.app.surface_amplitec_in_use = [Some((3, 1)), Some((1, 3))];
        p.frame();
        assert_eq!(p.app.surface_amplitec_in_use, [Some((3, 1)), Some((1, 3))], "pass {pass}: both hold");
        p.app.amplitec_switch_b = 4;
        p.frame();
        assert_eq!(p.app.surface_amplitec_in_use, [None, None], "pass {pass}: the ports moved apart");
        p.app.amplitec_switch_b = 3;
        p.frame();
        assert_eq!(p.app.surface_amplitec_in_use, [None, None], "pass {pass}: for good");
    }
}

/// A layer that changes on one panel drops the choices of that panel's layer being set up, and
/// keeps another panel's. Twice.
#[test]
fn a_layer_change_drops_only_its_own_panels_choices() {
    let file = settings_file();
    let mut p = Panel::new(&file, "layerkey:P1:key0:menu\nready:menu\n");
    p.app.surface_modules.push(("S6".into(), Module::StreonorS6, true));
    let (hub, s6) = (p.app.surface_panel("P1"), p.app.surface_panel("S6"));
    assert_ne!(hub, s6);
    for pass in 0..2 {
        p.app.surface_setup_choice.insert(("P1".into(), "key2".into()), true);
        p.app.surface_setup_choice.insert(("S6".into(), "key2".into()), true);
        let next = if pass == 0 { Some("menu".to_string()) } else { None };
        p.app.surface_set_layer(&hub, next, "");
        let left: Vec<_> = p.app.surface_setup_choice.keys().cloned().collect();
        assert_eq!(left, [("S6".to_string(), "key2".to_string())], "pass {pass}");
    }
}

/// A group key switches its group and lets go of the panel's PTT, on the way on and on the way
/// off. Twice.
#[test]
fn a_group_key_lets_go_of_the_ptt() {
    let file = settings_file();
    let mut p = Panel::new(&file, "masterhub:P1:key0:ptt\ngroup:Vol:P1:key1\nmember:Vol:K1:knob0:P1:key5:rx1_volume\n");
    p.app.thetis_ptt_allowed = true;
    let ptt = |p: &mut Panel| -> Vec<String> {
        p.app.drive_ptt();
        p.sent().into_iter().filter(|c| c.contains("Ptt(")).collect()
    };
    for on in [true, false, true, false] {
        p.input("P1", "key0", InputValue::Press(true));
        assert_eq!(ptt(&mut p), ["SetPtt(true)"], "{on}");
        p.press("P1", "key1");
        assert_eq!(p.app.surface_groups_on.is_on("Vol"), on);
        assert_eq!(ptt(&mut p), ["SetPtt(false)"], "{on}");
        p.input("P1", "key0", InputValue::Press(false));
        assert_eq!(ptt(&mut p), Vec::<String>::new(), "{on}");
    }
}

/// Without its equipment a key, a turn and a slide send nothing; with it each sends. Twice.
#[test]
fn nothing_goes_out_for_equipment_that_is_not_there() {
    let file = settings_file();
    let mut p = Panel::new(&file, "masterhub:P1:key0:radio2_band_up\nmasterhub:K1:knob0:radio2_volume\nmasterhub:K1:knob1:radio2_volume\n");
    for pass in 0..2 {
        for there in [false, true] {
            p.app.yaesu2_connected = there;
            assert_eq!(p.app.available(RadioFunction::Radio2BandUp), there);
            assert_eq!(p.app.available(RadioFunction::Radio2Volume), there);
            for (serial, control, value) in [("P1", "key0", InputValue::Press(true)), ("K1", "knob0", InputValue::Relative(2)), ("K1", "knob1", InputValue::Absolute(0.1)), ("K1", "knob1", InputValue::Absolute(0.6))] {
                p.input(serial, control, value);
                assert_eq!(p.sent().len(), usize::from(there), "pass {pass}: {control} {value:?}, there={there}");
            }
            p.input("P1", "key0", InputValue::Press(false));
            assert_eq!(p.sent(), Vec::<String>::new(), "pass {pass}: the release");
        }
    }
}

/// A press ends what a turn shows on its own key, not on another. Twice.
#[test]
fn a_press_leaves_the_turn_on_another_key() {
    let file = settings_file();
    let mut p = Panel::new(&file, "masterhub:K1:knob0:drive\ndisplay:K1:knob0:P1:key1\nmasterhub:P1:key1:rx1_audio\nmasterhub:P1:key2:ultrabeam_6m\n");
    let own = p.screen("P1", 1).title;
    for pass in 0..2 {
        p.turn("knob0", 1);
        let turned = p.screen("P1", 1).title;
        assert_ne!(turned, own, "pass {pass}: the drive");
        p.press("P1", "key2");
        assert_eq!(p.screen("P1", 1).title, turned, "pass {pass}: another key");
        p.press("P1", "key1");
        assert_eq!(p.screen("P1", 1).title, own, "pass {pass}: its own");
    }
}

/// The amplifiers' held power and each radio's microphone come from the engine; the key says the held
/// power, while what may not move under power goes by the power itself. Twice.
#[test]
fn the_held_power_is_what_the_key_says() {
    use sdr_remote_logic::state::RadioState;
    let file = settings_file();
    let mut p = Panel::new(&file, "masterhub:P1:key0:rf2k_power\n");
    let (tx, rx) = tokio::sync::watch::channel(RadioState::default());
    p.app.state_rx = rx;
    let start = Instant::now();
    for pass in 0..2u64 {
        let mut there = RadioState::default();
        let mut held: [sdr_remote_logic::held_power::HeldPower; 2] = Default::default();
        (there.rf2k_connected, there.spe_connected) = (true, true);
        (there.rf2k_forward_w, there.spe_power_w) = (800, 600);
        there.hold_amplifier_power(&mut held, start);
        (there.rf2k_forward_w, there.spe_power_w) = (5, 4);
        there.hold_amplifier_power(&mut held, start + Duration::from_millis(500));
        there.yaesu_mic_levels = [0.3, 0.4 + pass as f32 / 10.0];
        tx.send(there.clone()).unwrap();
        p.app.sync_state();
        assert_eq!((p.app.rf2k_held_power_w, p.app.spe_held_power_w), (800, 600), "pass {pass}");
        assert_eq!((p.app.rf2k_forward_w, p.app.spe_power_w), (5, 4), "pass {pass}: the power itself");
        assert_eq!(p.app.yaesu_mic_levels, there.yaesu_mic_levels, "pass {pass}");
        (p.app.connected, p.app.rf2k_connected) = (true, true);
        assert_eq!(sdr_remote_logic::radio_state::RadioView::value_text(&p.app, RadioFunction::Rf2kPower).as_deref(), Some("800 W"), "pass {pass}");
        tx.send(RadioState::default()).unwrap();
        p.app.sync_state();
        assert_eq!(p.app.rf2k_held_power_w, 0, "pass {pass}");
    }
}

/// One transmitter refused while another of ours goes on: the speaker stays muted, not even for a
/// moment open. Every two of the three, twice.
#[test]
fn a_refusal_of_one_transmitter_leaves_the_speaker_muted_for_the_other() {
    let file = settings_file();
    let mut p = Panel::new(&file, "masterhub:P1:key0:ptt\n");
    p.app.thetis_ptt_allowed = true;
    p.app.multi_tx = true;
    p.app.spike_protection = true;
    for pass in 0..2 {
        for (a, b) in [(0u8, 1u8), (1, 0), (0, 2), (2, 0), (1, 2), (2, 1)] {
            p.hold_ptt(a, true);
            p.hold_ptt(b, true);
            p.sent();
            for why in [super::sync_state::PttRelease::Refused, super::sync_state::PttRelease::RadioLeftTx] {
                p.app.release_tx_latch(a as usize, why, false);
                p.app.drive_ptt();
                assert_eq!(p.sent().iter().filter(|c| c.contains("Mute")).count(), 0, "pass {pass}: {a} refused, {b} on");
                p.hold_ptt(a, true);
                p.sent();
            }
            p.hold_ptt(a, false);
            p.hold_ptt(b, false);
            assert_eq!(p.sent().iter().filter(|c| *c == "SetPlaybackMute(false)").count(), 1, "pass {pass}");
        }
    }
}

/// The dial turned during an over, as a finger on its press does: after the power comes the S
/// reading, not the frequency of that turn; a turn after it shows the frequency. RX1 and RX2, twice.
#[test]
fn a_turn_during_an_over_does_not_come_back_after_it() {
    let file = settings_file();
    for turn in ["vfo_a_tune", "vfo_b_tune"] {
        let mut p = Panel::new(&file, &format!("masterhub:D1:dial:{turn}\nmasterhub:D1:dialpress:ptt\n"));
        p.app.thetis_ptt_allowed = true;
        let s = sdr_remote_core::s_meter::text(-85.0);
        for pass in 0..2 {
            p.input("D1", "dialpress", InputValue::Press(true));
            p.app.drive_ptt();
            (p.app.smeter, p.app.rx2_smeter, p.app.smeter_tx) = (13.0, -85.0, true);
            assert_eq!(p.screen("D1", 0).value, "13 W", "{turn} {pass}");
            p.input("D1", "dial", InputValue::Relative(1));
            p.input("D1", "dialpress", InputValue::Press(false));
            p.app.drive_ptt();
            assert!(p.screen("D1", 0).value.ends_with(" W"), "{turn} {pass}: it finishes");
            (p.app.smeter, p.app.smeter_tx) = (-85.0, false);
            assert_eq!(p.screen("D1", 0).value, s, "{turn} {pass}: the S reading at once");
            p.input("D1", "dial", InputValue::Relative(1));
            assert_ne!(p.screen("D1", 0).value, s, "{turn} {pass}: a turn after it shows the frequency");
            p.app.surface_memory.moved.clear();
        }
    }
}

/// Two controls on one function that has a step of its own: after the slider the knob takes that
/// step, and does not go on from the slider's place as well.
#[test]
fn a_knob_with_its_own_step_takes_only_that_after_a_slider() {
    let file = settings_file();
    let mut p = Panel::new(&file, "masterhub:K1:knob0:spectrum_zoom\nmasterhub:K1:fader0:spectrum_zoom\n");
    for pass in 0..2 {
        p.input("K1", "fader0", InputValue::Absolute(0.5));
        let slid = p.app.spectrum_zoom;
        let mut alone = Panel::new(&file, "masterhub:K1:knob0:spectrum_zoom\n");
        alone.app.spectrum_zoom = slid;
        alone.turn("knob0", 1);
        p.turn("knob0", 1);
        assert_ne!(p.app.spectrum_zoom, slid, "pass {pass}");
        assert_eq!(p.app.spectrum_zoom, alone.app.spectrum_zoom, "pass {pass}: the step alone");
    }
}

/// A line of a file for another kind of device gives a knob nothing to do: no colour of its own and
/// none on the screen it would show on.
#[test]
fn a_knob_mapped_for_another_device_lights_nothing() {
    let file = settings_file();
    let mut p = Panel::new(&file, "option:layered_displays:1\nstreonor:K1:knob0:drive\ndisplay:K1:knob0:P1:key4\n");
    for pass in 0..2 {
        assert_eq!(p.screen("P1", 4).frame, None, "pass {pass}");
        let leds = p.app.surface_memory.sent.leds["K1"].clone();
        assert_eq!(leds[0].0, leds[1].0, "pass {pass}: as a knob without anything: {leds:?}");
    }
}

/// A panel's PTT of a radio that is not there keys nothing, and one that went during the over is
/// let go by its key. Twice.
#[test]
fn a_panel_ptt_of_a_radio_that_is_not_there_only_lets_go() {
    let file = settings_file();
    let mut p = Panel::new(&file, "masterhub:P1:key1:yaesu_ptt\n");
    let ptt = |p: &mut Panel| -> Vec<String> {
        p.app.drive_ptt();
        p.sent().into_iter().filter(|c| c.contains("YaesuPtt(")).collect()
    };
    for pass in 0..2 {
        p.app.yaesu_connected = false;
        p.input("P1", "key1", InputValue::Press(true));
        assert_eq!(ptt(&mut p), Vec::<String>::new(), "pass {pass}: not there");
        assert_eq!(p.app.surface_memory.ptt.take("P1", "key1"), None, "pass {pass}: and holds nothing");
        p.input("P1", "key1", InputValue::Press(false));
        p.app.yaesu_connected = true;
        p.input("P1", "key1", InputValue::Press(true));
        assert_eq!(ptt(&mut p), ["SetYaesuPtt(true)"], "pass {pass}");
        p.app.yaesu_connected = false;
        p.input("P1", "key1", InputValue::Press(false));
        assert_eq!(ptt(&mut p), ["SetYaesuPtt(false)"], "pass {pass}: it went meanwhile");
        // On toggle the press that would switch it off still does.
        p.app.yaesu_connected = true;
        p.app.surface_config.ptt_toggle = true;
        p.press("P1", "key1");
        assert_eq!(ptt(&mut p), ["SetYaesuPtt(true)"], "pass {pass}: toggle");
        p.app.yaesu_connected = false;
        p.press("P1", "key1");
        assert_eq!(ptt(&mut p), ["SetYaesuPtt(false)"], "pass {pass}: toggle, it went meanwhile");
        p.app.surface_config.ptt_toggle = false;
    }
}

/// What a window key opened or closed is in the settings file at once, for the next start.
#[test]
fn a_window_key_is_kept_for_the_next_start() {
    let file = settings_file();
    let mut p = Panel::new(&file, "masterhub:P1:key0:radio1_window\nmasterhub:P1:key1:radio2_window\n");
    (p.app.yaesu_present_last, p.app.yaesu2_present_last) = (true, true);
    (p.app.yaesu_popout, p.app.yaesu2_popout) = (false, false);
    p.app.save_full_config();
    p.app.save_ptt_config();
    for open in [true, false, true, false] {
        p.press("P1", "key0");
        p.press("P1", "key1");
        let saved = super::config::load_config();
        assert_eq!((saved.yaesu_popout, saved.yaesu2_popout), (open, open));
    }
}

/// A window key with a picture has only whose window, the radio by its type; without one the word
/// Window stays.
#[test]
fn a_window_key_with_a_picture_names_only_whose() {
    let file = settings_file();
    let names = ["rx1", "rx2", "vrx1", "vrx2", "radio1", "radio2"];
    let config: String = names.iter().enumerate().map(|(i, n)| format!("masterhub:P1:key{i}:{n}_window\n")).collect();
    let mut p = Panel::new(&file, &config);
    (p.app.yaesu_present_last, p.app.yaesu2_present_last) = (true, true);
    (p.app.radios_known, p.app.yaesu_configured, p.app.yaesu2_configured) = (true, true, true);
    for (models, radios) in [((0, 1), ["FT991A", "FTX-1"]), ((1, 1), ["Radio1", "Radio2"])] {
        (p.app.yaesu_model, p.app.yaesu2_model) = models;
        let want = ["RX1", "RX2", "VRX1", "VRX2", radios[0], radios[1]];
        for picture in [true, false] {
            p.app.surface_icons.set_for_test(if picture { names.map(|n| format!("{n}_window")).to_vec() } else { Vec::new() });
            for (key, name) in want.iter().enumerate() {
                let c = p.screen("P1", key as u8);
                if picture {
                    assert_eq!((c.title.as_str(), c.value.as_str(), c.value_first), ("", *name, true));
                } else {
                    assert!(c.title.contains("Window") && c.title.contains(name) && !c.value_first, "{c:?}");
                }
            }
        }
    }
}

/// A level key shows the level of its own source, red from where the server tab is, and "--"
/// without a bar while that audio is off; a press on it does nothing.
#[test]
fn the_level_keys_show_their_source() {
    let file = settings_file();
    let names = ["mic", "rx1", "rx2", "vrx1", "vrx2", "radio1", "radio2"];
    let config: String = names.iter().enumerate().map(|(i, n)| format!("masterhub:P1:key{i}:{n}_level\n")).collect();
    let mut p = Panel::new(&file, &config);
    assert!(p.app.surface_levels_wanted());
    for _ in 0..2 {
        for on in [false, true] {
            (p.app.rx1_enabled, p.app.rx2_enabled, p.app.vrx1_enabled, p.app.vrx2_enabled, p.app.yaesu_enabled, p.app.yaesu2_enabled) = (on, on, on, on, on, on);
            for (key, level) in [0.9, 0.1, 0.2, 0.3, 0.4, 0.5, 0.6].into_iter().enumerate() {
                let c = p.screen("P1", key as u8);
                if on || key == 0 {
                    assert!((c.bar.unwrap() - level).abs() < 0.011, "{}: {c:?}", names[key]);
                    assert_eq!((c.value, c.bar_red_from), (super::audio_levels::level_text(level), Some(super::audio_levels::LEVEL_RED)));
                } else {
                    assert_eq!((c.value.as_str(), c.bar), ("--", None), "{}", names[key]);
                    assert_eq!(p.app.surface_levels.len(), 1, "nothing kept for when it comes back");
                }
                p.press("P1", &format!("key{key}"));
            }
            assert_eq!(p.sent(), Vec::<String>::new());
        }
    }
    let p = Panel::new(&file, ULTRABEAM);
    assert!(!p.app.surface_levels_wanted(), "no redraws for it");
}

/// The record key starts what is ticked, there and heard, and the same key ends it; without any of
/// that it does nothing. Twice, without the server tab drawn.
#[test]
fn the_record_key_starts_and_ends() {
    let file = settings_file();
    let mut p = Panel::new(&file, "masterhub:P1:key0:record\n");
    (p.app.rec_rx1, p.app.rec_rx2, p.app.rec_yaesu) = (true, true, false);
    for _ in 0..2 {
        (p.app.rx1_enabled, p.app.rx2_enabled) = (true, false);
        p.press("P1", "key0");
        let sent = p.sent();
        assert!(sent.len() == 1 && sent[0].starts_with("StartRecording { rx1: true, rx2: false, yaesu: false, yaesu2: false, vrx1: false, vrx2: false"), "{sent:?}");
        assert_eq!(p.app.is_on(RadioFunction::Record), Some(true));
        // The audio goes off meanwhile: it can still be ended.
        p.app.rx1_enabled = false;
        assert_eq!(p.screen("P1", 0).value, "", "still recording");
        p.press("P1", "key0");
        assert_eq!(p.sent(), ["StopRecording"]);
        assert_eq!(p.screen("P1", 0).value, "--", "nothing to record");
        p.press("P1", "key0");
        assert_eq!((p.sent(), p.app.recording), (Vec::new(), false));
    }
}

/// What the record key shows is what the engine says: lit at once, out again when no file opened,
/// still lit in a next session, and out when the engine ended it. Twice.
#[test]
fn the_record_key_follows_the_engine() {
    use sdr_remote_logic::state::RadioState;
    let file = settings_file();
    let mut p = Panel::new(&file, "masterhub:P1:key0:record\n");
    let (tx, rx) = tokio::sync::watch::channel(RadioState::default());
    p.app.state_rx = rx;
    let mut state = RadioState::default();
    state.connected = true;
    let mut say = |p: &mut Panel, recording: bool, new_session: bool| {
        state.recording = recording;
        state.session_generation += u64::from(new_session);
        tx.send(state.clone()).unwrap();
        p.app.sync_state();
        (p.app.thetis_configured, p.app.rx1_enabled, p.app.rec_rx1) = (true, true, true);
        p.sent();
        p.app.recording
    };
    say(&mut p, false, true);
    let a_while_later = |p: &mut Panel| p.app.record_asked = p.app.record_asked.map(|(on, _)| (on, Instant::now().checked_sub(Duration::from_secs(2)).unwrap()));
    for _ in 0..2 {
        p.press("P1", "key0");
        assert!(say(&mut p, false, false), "the engine does not know yet");
        a_while_later(&mut p);
        assert!(!say(&mut p, false, false), "no file opened");
        p.press("P1", "key0");
        assert!(say(&mut p, true, false) && say(&mut p, true, true), "it goes on in a next session");
        p.press("P1", "key0");
        assert!(!say(&mut p, true, false), "the engine does not know yet");
        assert!(!say(&mut p, false, false));
    }
}

/// The play key plays the ticked files and the same key ends it, with the engine's state coming in
/// after the press as it does: late at first, and off by itself when the file is out. Not while
/// recording.
#[test]
fn the_play_key_starts_and_ends() {
    use sdr_remote_logic::state::RadioState;
    let file = settings_file();
    let mut p = Panel::new(&file, "masterhub:P1:key0:play_recording\n");
    let (tx, rx) = tokio::sync::watch::channel(RadioState::default());
    p.app.state_rx = rx;
    p.app.last_recorded.clear();
    let mut state = RadioState::default();
    state.connected = true;
    let mut say = |p: &mut Panel, playing: bool, files: &[&str]| {
        state.playing = playing;
        state.last_recorded = files.iter().map(|f| (f.to_string(), format!("{f}.wav"))).collect();
        tx.send(state.clone()).unwrap();
        p.app.sync_state();
        p.sent();
    };
    say(&mut p, false, &[]);
    p.press("P1", "key0");
    assert_eq!(p.sent(), Vec::<String>::new(), "no recording yet");
    let files = ["RX1", "RX2"];
    let play = "PlayRecording { paths: [\"RX1.wav\", \"RX2.wav\"] }";
    say(&mut p, false, &files);
    for _ in 0..2 {
        p.press("P1", "key0");
        assert_eq!(p.sent(), [play]);
        say(&mut p, false, &files);
        assert!(p.app.playing, "the engine does not know yet");
        say(&mut p, true, &files);
        p.press("P1", "key0");
        assert_eq!(p.sent(), ["StopPlayback"]);
        say(&mut p, true, &files);
        assert!(!p.app.playing, "the engine does not know yet");
        say(&mut p, false, &files);
        // To its end: the key starts it again.
        p.press("P1", "key0");
        assert_eq!(p.sent(), [play]);
        say(&mut p, true, &files);
        say(&mut p, false, &files);
        assert!(!p.app.playing, "out");
        // A file that could not be read never plays: the key does not stay lit.
        p.press("P1", "key0");
        p.sent();
        p.app.play_asked = p.app.play_asked.map(|(on, _)| (on, Instant::now().checked_sub(Duration::from_secs(2)).unwrap()));
        say(&mut p, false, &files);
        assert!(!p.app.playing);
        p.app.recording = true;
        p.press("P1", "key0");
        assert_eq!(p.sent(), Vec::<String>::new(), "while recording");
        p.app.recording = false;
    }
    p.app.play_ticked = vec![false, true];
    p.press("P1", "key0");
    assert_eq!(p.sent(), ["PlayRecording { paths: [\"RX2.wav\"] }"]);
}

/// The state of a radio or RX2 is asked for while its window is open or a layer that is on shows
/// something of it, and let go of when neither does; twice through, and again in a new session. The
/// window key and the volume in the base ask for nothing. A group's screen asks also without its knob.
#[test]
fn a_layer_asks_for_the_radio_it_shows() {
    let file = settings_file();
    let mut p = Panel::new(
        &file,
        "option:layered_displays:1\nmasterhub:P1:key1:radio2_window\nmasterhub:K1:knob1:radio2_volume\nmasterhub:K1:knob0:vfo_a_volume\n\
         masterhub:P1:key6:rx2_window\nmasterhub:D1:dial:vfo_b_volume\nlayerkey:P1:key0:menu\n\
         in:menu:masterhub:K1:knob0:radio2_rf_power\nin:menu:display:K1:knob0:P1:key2\nready:menu\n\
         in:menu:group:Light:P1:key3\nmember:Light:K1:knob2:P1:key4:yaesu_rf_gain\n\
         in:menu:group:Off:P1:key5\nmember:Off:K1:knob2:P1:key4:rx2_agc_gain\n\
         in:menu:layerkey:P1:key7:menu/RX2\nin:menu/RX2:empty:K1:knob0\nin:menu/RX2:masterhub:P1:key8:rx2_mode_usb\nready:menu/RX2\n",
    );
    let mut state = sdr_remote_logic::state::RadioState::default();
    (state.connected, state.session_generation) = (true, 1);
    (state.yaesu_connected, state.yaesu2_connected) = (true, true);
    let (state_tx, state_rx) = tokio::sync::watch::channel(state.clone());
    p.app.state_rx = state_rx;
    (p.app.yaesu_popout, p.app.yaesu2_popout) = (false, false);
    // What was asked for in this frame, of RX2 and both radios.
    let asked = |p: &mut Panel| -> Vec<String> {
        p.sent();
        p.app.sync_state();
        p.sent().into_iter().filter(|c| c.contains("StateEnable")).map(|c| c.replace("SetControl(", "").replace("StateEnable", "").replace(')', "")).collect()
    };
    let none = Vec::<String>::new();
    // The first frame sees the new session, the second asks.
    asked(&mut p);
    asked(&mut p);
    for generation in 1..=2 {
        for pass in 0..2 {
            assert_eq!(asked(&mut p), none, "the base, pass {pass}");
            (p.app.yaesu_popout, p.app.yaesu2_popout) = (false, true);
            assert_eq!(asked(&mut p), ["Yaesu2, 1"], "the window, pass {pass}");
            (p.app.yaesu_popout, p.app.yaesu2_popout) = (false, false);
            assert_eq!(asked(&mut p), ["Yaesu2, 0"], "the window closed, pass {pass}");
            p.press("P1", "key0");
            assert_eq!(asked(&mut p), ["Yaesu2, 1"], "the layer, pass {pass}");
            assert_eq!(asked(&mut p), none, "once");
            // A layer under it with only RX2.
            p.press("P1", "key7");
            assert_eq!(asked(&mut p), ["Rx2, 1", "Yaesu2, 0"], "the RX2 layer, pass {pass}");
            p.press("P1", "key7");
            assert_eq!(asked(&mut p), ["Rx2, 0", "Yaesu2, 1"], "back, pass {pass}");
            // The window of VRX2 takes the frequency of RX2; over the RX2 layer nothing changes.
            p.app.vrx2_popout = true;
            assert_eq!(asked(&mut p), ["Rx2, 1"], "the window of VRX2, pass {pass}");
            p.press("P1", "key7");
            assert_eq!(asked(&mut p), ["Yaesu2, 0"]);
            p.app.vrx2_popout = false;
            assert_eq!(asked(&mut p), none, "the layer still shows it");
            // A new session with the RX2 layer on.
            state.session_generation += 10;
            state_tx.send(state.clone()).unwrap();
            let first = asked(&mut p);
            assert_eq!([first, asked(&mut p)].concat(), ["Rx2, 1", "Yaesu, 0", "Yaesu2, 0"], "a new session in the RX2 layer");
            p.press("P1", "key7");
            assert_eq!(asked(&mut p), ["Rx2, 0", "Yaesu2, 1"]);
            // The other radio is in a group: asked for while the group is on.
            p.press("P1", "key3");
            assert_eq!(asked(&mut p), ["Yaesu, 1"], "the group on, pass {pass}");
            // The knob is taken off the board: the group's screen still shows its radio. With the
            // screen away too nothing does. Both are put back.
            let modules = p.app.surface_modules.clone();
            p.app.surface_modules.retain(|m| m.0 != "K1");
            assert_eq!(asked(&mut p), ["Yaesu2, 0"], "the group without its knob");
            p.app.surface_modules.retain(|m| m.0 != "P1");
            assert_eq!(asked(&mut p), ["Yaesu, 0"], "nor its screen");
            p.app.surface_modules = modules.clone();
            assert_eq!(asked(&mut p), ["Yaesu, 1", "Yaesu2, 1"], "back");
            p.press("P1", "key3");
            assert_eq!(asked(&mut p), ["Yaesu, 0"], "the group off, pass {pass}");
            // The window opens and closes over the layer: nothing changes.
            (p.app.yaesu_popout, p.app.yaesu2_popout) = (false, true);
            assert_eq!(asked(&mut p), none);
            (p.app.yaesu_popout, p.app.yaesu2_popout) = (false, false);
            assert_eq!(asked(&mut p), none);
            p.app.surface_modules.retain(|m| m.0 != "K1");
            assert_eq!(asked(&mut p), ["Yaesu2, 0"], "without its module");
            p.app.surface_modules = modules;
            assert_eq!(asked(&mut p), ["Yaesu2, 1"], "back");
            if pass == 1 {
                // A new session with the layer on: the server has forgotten, so it is asked again.
                state.session_generation = generation + 1;
                state_tx.send(state.clone()).unwrap();
                let first = asked(&mut p);
                let both = [first, asked(&mut p)].concat();
                assert_eq!(both, ["Rx2, 0", "Yaesu, 0", "Yaesu2, 1"], "a new session");
            }
            p.press("P1", "key0");
            assert_eq!(asked(&mut p), ["Yaesu2, 0"], "back in the base, pass {pass}");
        }
    }
}

/// Until the server said the state of a radio or RX2 in this session its values show `--` and a turn
/// does nothing, also one right after a turn in the last session; after that they show the radio's
/// and a turn goes on from there.
#[test]
fn a_radio_not_heard_yet_shows_no_value() {
    let file = settings_file();
    let mut p = Panel::new(
        &file,
        "option:layered_displays:1\nmasterhub:K1:knob0:radio2_rf_power\ndisplay:K1:knob0:P1:key0\nmasterhub:K1:knob1:radio1_rf_power\n\
         display:K1:knob1:P1:key1\nmasterhub:K1:knob2:rx2_agc_gain\ndisplay:K1:knob2:P1:key2\nmasterhub:P1:key3:radio2_frequency\n\
         masterhub:P1:key4:radio1_mode_cycle\nmasterhub:P1:key5:rx2_show_frequency\nmasterhub:P1:key6:radio2_volume\n",
    );
    let mut state = sdr_remote_logic::state::RadioState::default();
    (state.connected, state.session_generation, state.rx2_present, state.radios_known) = (true, 0, true, true);
    (state.yaesu_connected, state.yaesu2_connected, state.thetis_configured) = (true, true, true);
    let (state_tx, state_rx) = tokio::sync::watch::channel(state.clone());
    p.app.state_rx = state_rx;
    let steps = [RadioFunction::Radio1Tune, RadioFunction::Radio2Tune, RadioFunction::VfoBTune, RadioFunction::Radio1ModeCycle, RadioFunction::Radio2ModeCycle, RadioFunction::Rx2ModeCycle];
    for session in 1..=3u8 {
        // A new session, in which nothing was said yet: what is in the state is the last one's.
        state.session_generation += 1;
        (state.rx2_heard, state.yaesu_heard, state.yaesu2_heard) = (false, false, false);
        state_tx.send(state.clone()).unwrap();
        p.app.sync_state();
        p.app.sync_state();
        p.sent();
        for k in 0..3 {
            p.turn(&format!("knob{k}"), 1);
            assert_eq!(p.screen("P1", k).value, "--", "knob {k}, session {session}");
        }
        for f in steps {
            assert!(p.app.run_relative(f, 1), "{f:?}");
        }
        // Nor a key that steps from where it is; a Yaesu takes its band and memory itself.
        // What switches goes on from where it is too; what works without is below. A key of one mode is
        // not lit, the AM key says AM, and a dial at rest shows no S reading of the last session.
        for &f in RadioFunction::ALL.iter().filter(|f| !f.acts_without_state()) {
            p.app.run_press(f, true);
            p.app.run_press(f, false);
            assert_eq!(p.sent(), Vec::<String>::new(), "{f:?}, session {session}");
            assert_eq!((p.app.is_on(f), p.app.channel_dbm(f)), (None, None), "{f:?}, session {session}");
        }
        assert!(p.app.key_content(RadioFunction::Rx2ModeAm).title.ends_with(" AM"), "session {session}");
        for &f in RadioFunction::ALL.iter().filter(|f| f.state_of().is_some() && f.acts_without_state()) {
            assert_eq!(p.app.is_on(f), f.ptt_target().map(|_| false), "{f:?}, session {session}");
            p.app.run_press(f, true);
            p.app.run_press(f, false);
            assert_eq!(p.sent().is_empty(), f.ptt_target().is_some(), "{f:?}, session {session}");
        }
        // The hold of those mode keys on what the server says is over.
        (p.app.tci_control_changed_at, p.app.yaesu_control_changed_at, p.app.yaesu2_control_changed_at) = (None, None, None);
        assert_eq!(p.app.dial_content(RadioFunction::VfoBTune, None).value, "--");
        // The button of the VRX2 window goes by the same rule as the key, which shows where VRX2 is.
        p.app.vrx_copy_vfo(super::VrxChannel::Vrx2);
        assert_eq!(p.sent(), Vec::<String>::new(), "session {session}");
        assert_ne!(p.app.value_text(RadioFunction::Vrx2CopyVfo).unwrap(), "--");
        for (f, sent) in [(RadioFunction::Radio1BandUp, "YaesuButton, 5"), (RadioFunction::Radio2BandDown, "Yaesu2Button, 6"), (RadioFunction::Radio1MemUp, "YaesuButton, 9"), (RadioFunction::Radio2MemDown, "Yaesu2Button, 10")] {
            p.app.run_press(f, true);
            p.app.run_relative(f, if sent.ends_with('5') || sent.ends_with('9') { 1 } else { -1 });
            assert_eq!(p.sent(), vec![format!("SetControl({sent})"); 2], "{f:?}");
        }
        assert_eq!((p.screen("P1", 4).value, p.screen("P1", 5).value), ("--".to_string(), "--".to_string()));
        assert_ne!(p.screen("P1", 6).value, "--", "the volume is the client's own");
        assert_eq!(p.sent(), Vec::<String>::new(), "session {session}");
        // One of them is heard, then all: each shows its own value and a turn goes on from it.
        (state.yaesu2_heard, state.yaesu2_freq_a, state.yaesu2_tx_power) = (true, 145_500_000, 10 + 10 * session);
        (state.yaesu_freq_a, state.yaesu_tx_power) = (14_074_000, 50 + session);
        (state.frequency_rx2_hz, state.rx2_agc_gain, state.frequency_hz) = (7_100_000, 60, 14_200_000);
        (state.mode_rx2, state.smeter_rx2) = (10, -73.0);
        state_tx.send(state.clone()).unwrap();
        p.app.sync_state();
        let power = format!("{} W", 10 + 10 * session);
        assert_eq!((p.screen("P1", 0).value, p.screen("P1", 1).value.as_str(), p.screen("P1", 2).value.as_str()), (power, "--", "--"));
        (state.yaesu_heard, state.rx2_heard) = (true, true);
        state_tx.send(state.clone()).unwrap();
        p.app.sync_state();
        assert_eq!((p.screen("P1", 1).value, p.screen("P1", 5).value), (format!("{} W", 50 + session), "7.100.000".to_string()));
        assert_eq!(p.app.is_on(RadioFunction::Rx2ModeAm), Some(true));
        assert!(p.app.key_content(RadioFunction::Rx2ModeAm).title.ends_with(" SAM"));
        assert_eq!(p.app.dial_content(RadioFunction::VfoBTune, None).value, sdr_remote_core::s_meter::text(-73.0));
        p.app.vrx_copy_vfo(super::VrxChannel::Vrx2);
        assert!(!p.sent().is_empty(), "session {session}");
        // Every frequency is the server's, also one that was turned right before the new session.
        assert_eq!((p.app.frequency_hz, p.app.rx2_frequency_hz, p.app.yaesu_freq_a, p.app.yaesu2_freq_a), (14_200_000, 7_100_000, 14_074_000, 145_500_000));
        p.sent();
        // Left in the hold of a turn: the next session does not go on from it.
        p.turn("knob0", 1);
        let turned = p.app.yaesu2_rf_power;
        assert!(turned > 10 + 10 * session as u16 && turned < 20 + 10 * session as u16, "{turned}");
        assert_eq!(p.sent(), [format!("SetControl(Yaesu2RfPower, {turned})")]);
        p.turn("knob1", 1);
        assert_eq!(p.sent(), [format!("SetControl(YaesuRfPower, {})", p.app.yaesu_rf_power)]);
        p.app.run_relative(RadioFunction::Radio2Tune, 1);
        assert_eq!(p.sent().len(), 1, "a tuning step");
        for f in [RadioFunction::VfoATune, RadioFunction::VfoBTune, RadioFunction::Radio1Tune] {
            p.app.run_relative(f, 1);
            assert_eq!(p.sent().len(), 1, "{f:?}");
        }
        for f in [RadioFunction::Radio1ModeCycle, RadioFunction::Rx2ModeCycle, RadioFunction::Rx2BandUp, RadioFunction::Vrx2CopyVfo] {
            p.app.run_press(f, true);
            assert!(!p.sent().is_empty(), "{f:?} once heard");
        }
    }
}

impl Panel {
    /// The view rows of a spectrum drawn once, as its screen does each frame: RX1, RX2, VRX1, VRX2.
    fn draw_view_rows(&mut self, of: usize) -> super::spectrum::ViewChanges {
        use super::spectrum::{spectrum_view_rows, FftControl, ViewControls};
        let (a, ctx) = (&mut self.app, &self.ctx);
        let (ref_db, auto_ref, range_db, zoom, pan, wf_contrast) = match of {
            0 => (&mut a.spectrum_ref_db, &mut a.auto_ref_enabled, &mut a.spectrum_range_db, &mut a.spectrum_zoom, &mut a.spectrum_pan, &mut a.waterfall_contrast),
            1 => (&mut a.rx2_spectrum_ref_db, &mut a.rx2_auto_ref_enabled, &mut a.rx2_spectrum_range_db, &mut a.rx2_spectrum_zoom, &mut a.rx2_spectrum_pan, &mut a.rx2_waterfall_contrast),
            2 => (&mut a.vrx1_ref_db, &mut a.vrx1_auto_ref, &mut a.vrx1_range_db, &mut a.vrx1_spectrum_zoom, &mut a.vrx1_pan, &mut a.vrx1_wf_contrast),
            _ => (&mut a.vrx2_ref_db, &mut a.vrx2_auto_ref, &mut a.vrx2_range_db, &mut a.vrx2_spectrum_zoom, &mut a.vrx2_pan, &mut a.vrx2_wf_contrast),
        };
        let rows = &mut Some(ViewControls {
            ref_db, auto_ref, range_db, zoom, pan, wf_contrast,
            fill_percent: &mut a.spectrum_fill_percent,
            allow_zoom_below_2x: &mut a.allow_zoom_below_2x,
            fft: FftControl::Shared { size_k: 32, ddc_rate_hz: 384_000, rx_label: "RX1" },
            height: None,
        });
        let mut changes = None;
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                if let Some(rows) = rows.take() {
                    changes = Some(spectrum_view_rows(ui, rows));
                }
            });
        });
        changes.expect("drawn")
    }
}

/// A knob on a range or a reference level goes on from where it is, one click at a time, with the
/// rows of that spectrum drawn between two clicks; a value between two steps comes onto a step.
#[test]
fn a_knob_on_range_or_reference_moves_while_the_rows_are_drawn() {
    use RadioFunction::*;
    let file = settings_file();
    let mut p = Panel::new(&file, "masterhub:P1:key0:ptt\n");
    p.app.allow_zoom_below_2x = true;
    let of = [
        (SpectrumRange, RefLevel),
        (Rx2SpectrumRange, Rx2RefLevel),
        (Vrx1SpectrumRange, Vrx1RefLevel),
        (Vrx2SpectrumRange, Vrx2RefLevel),
    ];
    for (i, (range, reference)) in of.into_iter().enumerate() {
        let view = |p: &Panel| match i {
            0 => (p.app.spectrum_range_db, p.app.spectrum_ref_db),
            1 => (p.app.rx2_spectrum_range_db, p.app.rx2_spectrum_ref_db),
            2 => (p.app.vrx1_range_db, p.app.vrx1_ref_db),
            _ => (p.app.vrx2_range_db, p.app.vrx2_ref_db),
        };
        for pass in 0..2 {
            // Down to the bottom of the range first, then each click up and down again.
            p.app.run_relative(range, -100);
            assert_eq!(view(&p).0, 20.0, "{range:?}");
            for (dir, end) in [(1i8, 130.0), (-1, 20.0)] {
                for click in 1..=22 {
                    p.app.run_relative(range, dir);
                    let turned = view(&p).0;
                    let changes = p.draw_view_rows(i);
                    assert!(!changes.range_db && !changes.ref_db, "drawing changes nothing");
                    let want = if dir > 0 { 20.0 + 5.0 * click as f32 } else { 130.0 - 5.0 * click as f32 };
                    assert_eq!((turned, view(&p).0), (want, want), "{range:?} pass {pass}");
                }
                assert_eq!(view(&p).0, end);
            }
            p.app.run_relative(reference, -100);
            for click in 1..=18 {
                p.app.run_relative(reference, 1);
                p.draw_view_rows(i);
                assert_eq!(view(&p).1, -90.0 + 5.0 * click as f32, "{reference:?} pass {pass}");
            }
        }
        // Auto follows the noise between two steps; the knob takes over from there.
        for (at, dir, want) in [(-33.4, 1, -30.0), (-33.4, -1, -40.0), (-31.0, 1, -25.0)] {
            match i {
                0 => p.app.spectrum_ref_db = at,
                1 => p.app.rx2_spectrum_ref_db = at,
                2 => p.app.vrx1_ref_db = at,
                _ => p.app.vrx2_ref_db = at,
            }
            p.app.run_relative(reference, dir);
            assert_eq!(view(&p).1, want, "{reference:?} from {at}");
        }
    }
}

/// The slider of RIT and XIT: drawing it changes nothing, also an offset that is no whole step, and
/// the wheel goes a step from 0. Twice, for a second drawing starts from what the first left.
#[test]
fn the_rit_slider_leaves_the_offset_alone_until_it_is_moved() {
    let ctx = egui::Context::default();
    let draw = |offset: &mut i16, events: Vec<egui::Event>| {
        let mut moved = false;
        let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(400.0, 100.0))), events, ..Default::default() };
        let _ = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| moved = super::helpers::rit_slider(ui, offset));
        });
        moved
    };
    for at in [0, 10, -10, 37, -1, 9_999, -9_999, 12_000] {
        let mut offset = at;
        for _ in 0..2 {
            assert!(!draw(&mut offset, vec![]), "{at}: nothing to send");
            assert_eq!(offset, at);
        }
    }
    // Over the slider, then a notch up and two down.
    let mut offset = 0;
    let over = egui::pos2(30.0, 16.0);
    draw(&mut offset, vec![egui::Event::PointerMoved(over)]);
    let notch = |up: f32| vec![egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Line, delta: egui::vec2(0.0, up), modifiers: Default::default() }];
    assert!(draw(&mut offset, notch(1.0)));
    assert_eq!(offset, 10);
    for want in [0, -10] {
        assert!(draw(&mut offset, notch(-1.0)));
        assert_eq!(offset, want);
    }
    // Dragged over its whole width and out on either side: whole steps, and the limits at the ends.
    let button = |pos, pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
    draw(&mut offset, vec![egui::Event::PointerMoved(over), button(over, true)]);
    let mut seen = Vec::new();
    for x in (-40..=300).chain((-40..300).rev()) {
        draw(&mut offset, vec![egui::Event::PointerMoved(egui::pos2(x as f32, 16.0))]);
        assert!(offset % 10 == 0 || offset.abs() == 9_999, "{offset}");
        seen.push(offset);
    }
    draw(&mut offset, vec![button(egui::pos2(-40.0, 16.0), false)]);
    assert_eq!((seen.iter().min(), seen.iter().max()), (Some(&-9_999), Some(&9_999)));
    assert!(seen.iter().filter(|o| **o == -9_999).count() > 2 && seen.len() > 600);
    assert_eq!(offset, -9_999);
}

/// The NR keys and knob follow the steps of the radio software, and those of the next one when the
/// server behind the next session has another: hpsdr-rs, then Thetis, twice. A press of the toggle
/// goes through every step as one of the level does, and both show the step asked at once.
#[test]
fn the_nr_keys_have_the_steps_of_the_radio_software() {
    use RadioFunction::*;
    let file = settings_file();
    let mut p = Panel::new(&file, "masterhub:P1:key0:ptt\n");
    for hpsdr_rs in [true, false, true, false] {
        p.app.radio_is_hpsdr_rs = hpsdr_rs;
        let names: &[&str] = if hpsdr_rs { &["NR", "NR2", "NNR"] } else { &["NR 1", "NR 2", "NR 3", "NR 4"] };
        for (level_key, toggle, control, rx2) in [(NrLevel, NrToggle, "NoiseReduction", false), (Rx2NrLevel, Rx2NrToggle, "Rx2NoiseReduction", true)] {
            let says = |p: &mut Panel, level: usize| if rx2 { p.app.rx2_nr_level = level as u8 } else { p.app.nr_level = level as u8 };
            for (level, name) in names.iter().enumerate().map(|(i, n)| (i + 1, *n)) {
                let want = |to: usize| vec![format!("SetControl({control}, {to})")];
                // The step before it, and a press of either key or a turn asks for this one.
                let now = |p: &Panel| if rx2 { p.app.rx2_nr_level } else { p.app.nr_level };
                for how in 0..3 {
                    says(&mut p, level - 1);
                    match how {
                        0 => p.app.run_press(level_key, true),
                        1 => p.app.run_press(toggle, true),
                        _ => {
                            p.app.run_relative(level_key, 1);
                        }
                    }
                    assert_eq!(p.sent(), want(level), "{hpsdr_rs} {level_key:?} {how}");
                    if how < 2 {
                        assert_eq!(now(&p), level as u8, "{hpsdr_rs} {level_key:?} {how}: shown at once");
                    }
                }
                says(&mut p, level);
                for key in [level_key, toggle] {
                    assert_eq!(p.app.value_text(key).as_deref(), Some(name));
                }
                p.app.run_relative(level_key, -1);
                assert_eq!(p.sent(), want(level - 1));
            }
            // Past the last: a press goes to off, a knob stays.
            p.app.run_relative(level_key, 1);
            assert_eq!(p.sent(), Vec::<String>::new());
            for key in [level_key, toggle] {
                says(&mut p, names.len());
                p.app.run_press(key, true);
                assert_eq!(p.sent(), [format!("SetControl({control}, 0)")], "{key:?}");
            }
            says(&mut p, 0);
            assert_eq!(p.app.value_text(level_key).as_deref(), Some("NR off"));
        }
    }
}

/// NB of RX2 shows the step the radio software is on, as that of RX1, also when it was set there and
/// not here; a press on RX1's shows its new state at once, as RX2's; twice, in two sessions.
#[test]
fn the_nb_step_is_that_of_the_radio_for_both_receivers() {
    use sdr_remote_logic::state::RadioState;
    let file = settings_file();
    let mut p = Panel::new(&file, "masterhub:P1:key0:ptt\n");
    let mut there = RadioState::default();
    there.connected = true;
    let (tx, rx) = tokio::sync::watch::channel(there.clone());
    p.app.state_rx = rx;
    for session in 0..2 {
        there.session_generation += 1;
        for step in [2u8, 1, 0, 2] {
            (there.nb_enable, there.nb_level, there.rx2_nb_level) = (step > 0, step, step);
            tx.send(there.clone()).unwrap();
            p.app.sync_state();
            assert_eq!((p.app.nb_level, p.app.rx2_nb_level), (step, step), "session {session}");
            for key in [RadioFunction::NbToggle, RadioFunction::Rx2NbToggle] {
                assert_eq!(p.app.is_on_now(key), Some(step > 0), "session {session} {key:?} {step}");
            }
        }
        // A press shows its new state at once, before the radio says it, as RX2's already did.
        p.sent();
        for key in [RadioFunction::NbToggle] {
            let before = p.app.is_on_now(key);
            p.app.run_press(key, true);
            let (level, sent) = (p.app.rx2_nb_level, p.sent());
            assert_eq!(sent.len(), 1, "session {session} {key:?} {sent:?}");
            assert_eq!(p.app.is_on_now(key), before.map(|on| !on), "session {session} {key:?}: at once ({level} {sent:?})");
        }
    }
}

/// The pan and the waterfall contrast show on a panel where they stand.
#[test]
fn pan_and_contrast_show_their_value() {
    use RadioFunction::*;
    let file = settings_file();
    let mut p = Panel::new(&file, "masterhub:P1:key0:ptt\n");
    let text = |p: &Panel, f| p.app.value_text(f).unwrap();
    for (pan, contrast, zoom_rx2) in [(SpectrumPan, WaterfallContrast, false), (Rx2SpectrumPan, Rx2WaterfallContrast, true)] {
        (p.app.spectrum_zoom, p.app.rx2_spectrum_zoom) = if zoom_rx2 { (2.0, 32.0) } else { (32.0, 2.0) };
        if zoom_rx2 { p.app.rx2_waterfall_contrast = 1.2 } else { p.app.waterfall_contrast = 1.2 };
        assert_eq!((text(&p, pan), text(&p, contrast)), ("0%".into(), "1.2".into()));
        for _ in 0..2 {
            // Four notches of a tenth of what 32x allows, and back.
            for _ in 0..4 {
                p.app.run_relative(pan, 1);
            }
            assert_eq!(text(&p, pan), "+40%");
            for _ in 0..4 {
                p.app.run_relative(pan, -1);
            }
            assert_eq!(text(&p, pan), "0%", "and no minus nothing");
            p.app.run_relative(pan, -2);
            assert_eq!(text(&p, pan), "-20%");
            p.app.run_relative(pan, 2);
        }
        p.app.run_relative(contrast, 2);
        assert_eq!(text(&p, contrast), "1.5");
    }
}

/// What the LEDs of the knobs and of the faders say: a function in blue, one that is on in green, a
/// control and its screen in one colour, a layer key in green on its layer, off for equipment that is
/// not there, nothing on a free one; each with its own brightness, and below 1 a darker colour. And
/// they are sent only when something changed. Twice.
#[test]
fn the_leds_say_what_a_knob_does() {
    const BLUE: [u8; 3] = [40, 120, 255];
    const GREEN: [u8; 3] = [40, 220, 90];
    const FREE: [u8; 3] = [0, 0, 0];
    let file = settings_file();
    let mut p = Panel::new(
        &file,
        "masterhub:K1:knob0:vfo_a_volume\nmasterhub:K1:knobpress0:rx2_toggle\nmasterhub:K1:knob1:drive\ndisplay:K1:knob1:P1:key4\nlayerkey:K1:knobpress2:menu\nready:menu\n\
         masterhub:F1:fader0:radio2_volume\nmasterhub:F1:fader1:vfo_a_volume\nled:F1:fader1:0.5\nmasterhub:F1:fader2:drive\ndisplay:F1:fader2:P1:key4\nmasterhub:F1:fader3:rx2_volume\nled:F1:fader3:40\n",
    );
    p.app.surface_modules.push(("F1".into(), Module::Fader, true));
    let of = |p: &mut Panel, serial: &str| {
        p.frame();
        p.app.surface_memory.sent.leds[serial].clone()
    };
    let full = sdr_remote_surface::mapping::led_output(p.app.surface_config.brightness("K1", "knob0", None)).0;
    for pass in 0..2 {
        p.app.rx2_enabled = false;
        p.app.yaesu2_connected = true;
        p.app.surface_layers.clear();
        let paired = of(&mut p, "K1")[1].0;
        assert!(![BLUE, GREEN, FREE].contains(&paired), "{paired:?}");
        assert_eq!(of(&mut p, "K1"), [(BLUE, full), (paired, full), (BLUE, full)], "pass {pass}");
        assert_eq!(of(&mut p, "F1"), [(BLUE, full), ([20, 60, 128], 1), (paired, full), (BLUE, 40), (FREE, full)], "pass {pass}");
        p.app.rx2_enabled = true;
        p.app.yaesu2_connected = false;
        p.app.surface_layers.insert(sdr_remote_surface::masterhub::DEVICE.to_string(), "menu".to_string());
        assert_eq!(of(&mut p, "K1"), [(GREEN, full), (FREE, full), (GREEN, full)], "pass {pass}: its press on, one shown on a key that is empty here, and the layer");
        assert_eq!(of(&mut p, "F1")[0].1, 0, "pass {pass}: the radio is not there");
        p.app.surface_memory.sent.leds.insert("K1".to_string(), Vec::new());
        p.frame();
        assert_eq!(p.app.surface_memory.sent.leds["K1"].len(), 3, "pass {pass}: sent again when it differs");
    }
    // A knob shown on a key without doing anything has no colour of it; one of which only the press,
    // or only the turn, is of equipment that is there stays lit, and one of neither goes off.
    let mut p = Panel::new(
        &file,
        "display:K1:knob0:P1:key4\nmasterhub:K1:knob1:radio2_volume\nmasterhub:K1:knobpress1:rx1_audio\nmasterhub:K1:knob2:radio2_volume\nmasterhub:K1:knobpress2:radio2_audio\n",
    );
    for pass in 0..2 {
        p.app.yaesu2_connected = true;
        let there = of(&mut p, "K1");
        assert_eq!((there[0], there[1].1, there[2].1), ((FREE, full), full, full), "pass {pass}");
        p.app.yaesu2_connected = false;
        assert_eq!(of(&mut p, "K1").iter().map(|l| l.1).collect::<Vec<_>>(), [full, full, 0], "pass {pass}");
    }
    let mut p = Panel::new(&file, "masterhub:K1:knobpress0:radio2_audio\n");
    p.app.yaesu2_connected = false;
    assert_eq!(of(&mut p, "K1")[0].1, 0, "a press alone");
    // A group's line in the file may name the press of a knob: its LED has the group's colour then,
    // and only while the group is on.
    let mut p = Panel::new(&file, "group:Vol:P1:key1\nmember:Vol:K1:knobpress0:P1:key5:rx1_volume\n");
    for pass in 0..2 {
        let off = of(&mut p, "K1")[0].0;
        assert_eq!(off, FREE, "pass {pass}");
        p.app.surface_groups_on.toggle(&p.app.surface_config, "Vol");
        let led = of(&mut p, "K1")[0].0;
        assert_eq!((Some(led), led == FREE), (p.screen("P1", 5).frame, false), "pass {pass}");
        p.app.surface_groups_on.toggle(&p.app.surface_config, "Vol");
    }
}

/// A knob on a function with a position goes on from what it set itself while the server still says
/// the old value, from the server's once that is over or in a new session; a slider's position counts
/// as set too, and a function with a step of its own takes that. Twice.
#[test]
fn a_knob_goes_on_from_its_own_last_step() {
    let file = settings_file();
    let mut p = Panel::new(&file, "masterhub:K1:knob0:drive\nmasterhub:K1:knob1:vfo_a_tune\nmasterhub:K1:knob2:spectrum_zoom\n");
    let after = |p: &mut Panel, steps: i8| {
        p.app.drive_level = 50;
        p.turn("knob0", steps);
        p.sent();
        p.app.drive_level
    };
    for pass in 0..2 {
        p.app.surface_memory.steps.clear();
        assert_eq!(after(&mut p, 2), 54, "pass {pass}: two steps of two from the server's 50");
        assert_eq!(after(&mut p, 1), 56, "pass {pass}: on from its own");
        assert_eq!(after(&mut p, -3), 50, "pass {pass}: and back");
        p.input("K1", "knob0", InputValue::Absolute(0.2));
        assert_eq!(after(&mut p, 1), 22, "pass {pass}: from where a slider put it");
        p.app.surface_memory.steps.clear();
        assert_eq!(after(&mut p, 1), 52, "pass {pass}: a new session");
        let long_ago = Instant::now().checked_sub(Duration::from_secs(5)).unwrap();
        p.app.surface_memory.steps.set(RadioFunction::Drive, 0.9, long_ago);
        assert_eq!(after(&mut p, 1), 52, "pass {pass}: the server has long said it");
        p.input("K1", "knob0", InputValue::Absolute(1.0));
        assert_eq!(after(&mut p, 5), 100, "pass {pass}: not past the top");
        p.turn("knob1", 1);
        assert_eq!(p.sent().len(), 1, "pass {pass}: the frequency has its own step");
        p.app.spectrum_zoom = 2.0;
        p.turn("knob2", 1);
        assert!((p.app.spectrum_zoom - 2.2).abs() < 0.01, "pass {pass}: the zoom too, and only that: {}", p.app.spectrum_zoom);
        // RX2 not heard yet in this session: nothing to go on from, so nothing goes out.
        p.app.state_heard[0] = false;
        p.app.surface_config = SurfaceConfig::parse("masterhub:K1:knob0:drive\nmasterhub:K1:knob1:rx2_agc_gain\nmasterhub:K1:knob2:spectrum_zoom\n").0;
        p.sent();
        p.turn("knob1", 3);
        assert_eq!(p.sent(), Vec::<String>::new(), "pass {pass}: not heard");
        p.app.state_heard[0] = true;
        p.turn("knob1", 3);
        assert_eq!(p.sent().len(), 1, "pass {pass}: heard");
        p.app.surface_config = SurfaceConfig::parse("masterhub:K1:knob0:drive\nmasterhub:K1:knob1:vfo_a_tune\nmasterhub:K1:knob2:spectrum_zoom\n").0;
    }
}

/// The wait of the microphone goes out before the PTT it is for, of the path that goes on, and is 0
/// without spike protection; a release sends none. Every transmitter, twice.
#[test]
fn the_wait_of_the_microphone_goes_before_its_ptt() {
    let file = settings_file();
    let mut p = Panel::new(&file, "masterhub:P1:key0:ptt\n");
    p.app.thetis_ptt_allowed = true;
    (p.app.mic_gate_delay_thetis_ms, p.app.mic_gate_delay_yaesu_ms) = (110, 220);
    for pass in 0..2 {
        for spike in [true, false] {
            p.app.spike_protection = spike;
            for (target, wait, ptt) in [(0u8, 110, "SetPtt(true)"), (1, 220, "SetYaesuPtt(true)"), (2, 220, "SetYaesu2Ptt(true)")] {
                p.hold_ptt(target, true);
                let sent: Vec<String> = p.sent().into_iter().filter(|c| c.contains("Gate") || c.contains("Ptt(")).collect();
                assert_eq!(sent, [format!("SetMicGateDelayMs({})", if spike { wait } else { 0 }), ptt.to_string()], "pass {pass}");
                p.hold_ptt(target, false);
                assert_eq!(p.sent().iter().filter(|c| c.contains("Gate")).count(), 0, "pass {pass}: {target}");
            }
        }
    }
}

/// An N4 Pro gets its ten keys, the four zones of its strip, the strip behind them (taken away
/// when it shows no meter) and its rings when it appears: a ring
/// round a knob with a function lit at its `led` line, the others dark; once, and again when it is
/// put back. Twice.
#[test]
fn an_n4_pro_gets_its_zones_and_its_rings() {
    use crate::surface::SurfaceOutput::{Leds, Screen};
    let file = settings_file();
    let mut p = Panel::new(&file, "n4pro:N4:knob1:vfo_a_volume\nn4pro:N4:knob3:drive\nled:N4:knob3:50\nn4pro:N4:strip2:rx1_audio\n");
    let open = p.app.surface.open_for_test("N4");
    for pass in 0..2 {
        p.events.send(SurfaceEvent::Appeared { serial: "N4".into(), module: Module::N4Pro, software_ok: true }).unwrap();
        p.frame();
        let out: Vec<_> = open.try_iter().map(|(_, o)| o).collect();
        let mut screens: Vec<u8> = out.iter().filter_map(|o| if let Screen { screen, .. } = o { Some(*screen) } else { None }).collect();
        screens.sort();
        assert_eq!(screens, (0..15).collect::<Vec<u8>>(), "pass {pass}: keys, zones and the strip behind them");
        let leds: Vec<_> = out.iter().filter_map(|o| if let Leds(l) = o { Some(l.clone()) } else { None }).collect();
        assert_eq!(leds.len(), 1, "pass {pass}: one row of rings");
        let lit: Vec<bool> = leds[0].iter().map(|(c, b)| *b > 0 && c.iter().any(|x| *x > 0)).collect();
        assert_eq!(lit, [false, true, false, true], "pass {pass}: the rings of knob1 and knob3 only");
        let default = sdr_remote_surface::mapping::LED_BRIGHTNESS;
        assert_eq!((leds[0][1].1, leds[0][3].1), (default, 50), "pass {pass}: the fourth ring at its led line, the second at the default");
        assert_eq!(leds[0][1].0, sdr_remote_logic::panel_leds::LED_MAPPED, "pass {pass}: a function's colour");
        p.frame();
        assert_eq!(open.try_iter().count(), 0, "pass {pass}: once");
    }
}

/// A knob shown on the dial gives the dial's border the colour of the knob's LED, as with a key;
/// taken off the dial it has none, and shown again the same colour. Twice.
#[test]
fn a_knob_shown_on_the_dial_gives_it_a_border() {
    let file = settings_file();
    let mut p = Panel::new(&file, "option:layered_displays:1\nmasterhub:K1:knob0:vfo_a_volume\n");
    for pass in 0..2 {
        assert!(p.app.surface_config.set_display(None, "K1", "knob0", "D1", "dial"), "pass {pass}");
        p.frame();
        let led = p.app.surface_memory.sent.leds.get("K1").map(|l| l[0].0);
        assert!(led.is_some_and(|c| c != sdr_remote_logic::panel_leds::LED_MAPPED), "pass {pass}: a pair's colour: {led:?}");
        assert_eq!(p.screen("D1", 0).frame, led, "pass {pass}: the dial's border in the knob's colour");
        p.app.surface_config.displays.clear();
        p.frame();
        assert_eq!(p.screen("D1", 0).frame, None, "pass {pass}: not shown there, no border");
    }
}

/// An N4 Pro's rings follow the active layer: a layer with its own led line and function for the
/// fourth ring sends that, and back on the base the base's goes out again. A second press of the
/// layer key before the layer is written on the panel does not go back, and sends no rings; written,
/// it does. Twice, with the numbers the panel really took.
#[test]
fn an_n4_pro_s_rings_follow_its_layer() {
    use crate::surface::SurfaceOutput::Leds;
    let file = settings_file();
    let mut p = Panel::new(
        &file,
        "n4pro:N4:knob3:drive\nled:N4:knob3:50\nlayerkey:N4:key4:menu\nready:menu\nin:menu:led:N4:knob3:20\nin:menu:n4pro:N4:knob2:drive\n",
    );
    let open = p.app.surface.open_for_test("N4");
    p.events.send(SurfaceEvent::Appeared { serial: "N4".into(), module: Module::N4Pro, software_ok: true }).unwrap();
    p.frame();
    let last = std::cell::Cell::new(0u64);
    let rings = || -> Vec<Vec<([u8; 3], u8)>> {
        open.try_iter()
            .inspect(|(n, _)| last.set(last.get().max(*n)))
            .map(|(_, o)| o)
            .filter_map(|o| if let Leds(l) = o { Some(l) } else { None })
            .collect()
    };
    use sdr_remote_logic::panel_leds::{LED_FREE as FREE, LED_MAPPED as MAPPED};
    let default = sdr_remote_surface::mapping::LED_BRIGHTNESS;
    let base = vec![(FREE, default), (FREE, default), (FREE, default), (MAPPED, 50)];
    let layer = vec![(FREE, default), (FREE, default), (MAPPED, default), (MAPPED, 20)];
    assert_eq!(rings(), vec![base.clone()]);
    for pass in 0..2 {
        // Everything sent is on the panel before the press: the layer goes on.
        p.app.surface.set_shown_for_test("N4", last.get());
        p.press("N4", "key4");
        assert_eq!(rings(), vec![layer.clone()], "pass {pass}: the layer's");
        p.frame();
        rings();
        // A second press before the layer is on the panel: what the key does there is not shown yet.
        p.press("N4", "key4");
        assert_eq!(p.app.surface_layer_of("N4").as_deref(), Some("menu"), "pass {pass}: before it is written, no way back");
        assert_eq!(rings(), Vec::<Vec<([u8; 3], u8)>>::new(), "pass {pass}: and no rings of the base");
        p.app.surface.set_shown_for_test("N4", last.get());
        p.press("N4", "key4");
        assert_eq!(rings(), vec![base.clone()], "pass {pass}: written, the base's again");
        p.frame();
        rings();
    }
}

/// An N4 Pro's ring below brightness 2 is taken up to 2 in its full colour, for lower its colour is
/// not its colour; 0 stays off, and above 2 a ring is as its led line says. Twice.
#[test]
fn an_n4_pro_ring_is_never_dimmer_than_its_colour_allows() {
    use crate::surface::SurfaceOutput::Leds;
    let file = settings_file();
    let mut lines = String::new();
    for (knob, level) in ["0", "0.5", "1", "3"].iter().enumerate() {
        lines += &format!("n4pro:N4:knob{knob}:vfo_a_volume\nled:N4:knob{knob}:{level}\n");
    }
    let mut p = Panel::new(&file, &lines);
    let open = p.app.surface.open_for_test("N4");
    for pass in 0..2 {
        p.events.send(SurfaceEvent::Appeared { serial: "N4".into(), module: Module::N4Pro, software_ok: true }).unwrap();
        p.frame();
        let leds: Vec<_> = open.try_iter().map(|(_, o)| o).filter_map(|o| if let Leds(l) = o { Some(l) } else { None }).collect();
        assert_eq!(leds.len(), 1, "pass {pass}");
        let brightness: Vec<u8> = leds[0].iter().map(|(_, b)| *b).collect();
        assert_eq!(brightness, [0, 2, 2, 3], "pass {pass}: off, taken up to 2 twice, as it says");
        for ring in 1..4 {
            assert_eq!(leds[0][ring].0, sdr_remote_logic::panel_leds::LED_MAPPED, "pass {pass}: ring {ring} in its full colour");
        }
    }
}

/// A zone of an N4 Pro's strip runs its function on a tap (press and release in one batch, as the
/// panel gives it), and a swipe turns its function each way; twice each.
#[test]
fn a_zone_and_a_swipe_of_the_strip_run_their_functions() {
    let file = settings_file();
    let mut p = Panel::new(&file, "n4pro:N4:strip1:vrx2_copy_vfo\nn4pro:N4:swipe:vrx2_filter_widen\n");
    p.app.surface_modules.push(("N4".into(), Module::N4Pro, true));
    for khz in [7_100u64, 14_250] {
        p.app.rx2_frequency_hz = khz * 1_000;
        let shown = p.mark("N4");
        p.events.send(SurfaceEvent::Input { serial: "N4".into(), control: "strip1".into(), value: InputValue::Press(true), shown, others: p.app.surface.others("N4") }).unwrap();
        p.input("N4", "strip1", InputValue::Press(false));
        assert_eq!(p.sent(), [format!("SetVrx2Frequency({})", khz * 1_000)], "a tap");
        p.app.vrx2_mode = 0;
        (p.app.vrx2_filter_low_hz, p.app.vrx2_filter_high_hz) = (0, 2_375);
        p.input("N4", "swipe", InputValue::Relative(1));
        p.input("N4", "swipe", InputValue::Relative(-1));
        assert_eq!(p.sent(), ["SetVrxFilter(1, 0, 2687)", "SetVrxFilter(1, 0, 2375)"], "a swipe each way");
    }
}

/// An N4 Pro's carousel goes through its layers as a layer key does, up to the last and back, and
/// no further: a PTT held stays on while it turns and stops when its key is let go in another
/// layer. Its press switches it off, back to the base where the knob is its own, and on again, to
/// its first layer; the file keeps which. Twice.
#[test]
fn a_carousel_keeps_a_held_ptt_and_its_state_in_the_file() {
    let file = settings_file();
    let path = super::surface_screen::surface_file().unwrap();
    let mut p = Panel::new(&file, "carousel:n4pro:N4:knob0:on:A,B\nready:A\nready:B\nn4pro:N4:key0:ptt\nin:A:n4pro:N4:key1:rx1_audio\nn4pro:N4:knob0:vfo_a_volume\nin:B:n4pro:N4:knob0:vfo_a_volume\n");
    p.app.surface_modules.push(("N4".into(), Module::N4Pro, true));
    let panel = p.app.surface_panel("N4");
    for pass in 0..2 {
        p.app.surface_set_layer(&panel, None, "");
        p.input("N4", "key0", InputValue::Press(true));
        assert!(p.app.thetis_latches.surface, "pass {pass}: held");
        for (n, layer) in ["A", "B", "B"].into_iter().enumerate() {
            p.input("N4", "knob0", InputValue::Relative(1));
            assert_eq!(p.app.surface_layer_of_panel(&panel).as_deref(), Some(layer), "pass {pass}: detent {n}, no further than the last");
            assert!(p.app.thetis_latches.surface, "pass {pass}: still held after detent {n}");
        }
        for _ in 0..2 {
            p.input("N4", "knob0", InputValue::Relative(-1));
            assert_eq!(p.app.surface_layer_of_panel(&panel).as_deref(), Some("A"), "pass {pass}: turned back, no further than the first");
        }
        p.input("N4", "knob0", InputValue::Relative(1));
        assert_eq!(p.app.surface_layer_of_panel(&panel).as_deref(), Some("B"), "pass {pass}: and on again");
        let carousel = |active| Some(Strip::Carousel { layers: vec!["A".to_string(), "B".to_string()], active });
        assert_eq!(p.screen("N4", 10).strip, carousel(Some(1)), "pass {pass}: the zone above the knob shows it");
        assert_eq!(p.screen("N4", 13).strip, None, "pass {pass}: another zone does not");
        p.input("N4", "key0", InputValue::Press(false));
        assert!(!p.app.thetis_latches.surface && p.app.surface_memory.ptt.is_empty(), "pass {pass}: let go in another layer");
        // Off: the press switches it, the file says so, the panel is back in the base and the knob
        // leaves the layer alone.
        p.input("N4", "knobpress0", InputValue::Press(true));
        assert!(std::fs::read_to_string(&path).unwrap().contains("carousel:n4pro:N4:knob0:off:A,B\n"), "pass {pass}: off in the file");
        assert_eq!(p.app.surface_layer_of_panel(&panel), None, "pass {pass}: off, back to the base");
        p.app.vfo_a_volume = 0.5;
        p.input("N4", "knob0", InputValue::Relative(1));
        assert_eq!(p.app.surface_layer_of_panel(&panel), None, "pass {pass}: off, the knob changes no layer");
        assert!(p.app.vfo_a_volume > 0.5, "pass {pass}: off, the knob does its own function");
        assert_eq!(p.screen("N4", 10).strip, None, "pass {pass}: off, the zone is its own again");
        p.input("N4", "knobpress0", InputValue::Press(true));
        assert!(std::fs::read_to_string(&path).unwrap().contains("carousel:n4pro:N4:knob0:on:A,B\n"), "pass {pass}: on again in the file");
        assert_eq!(p.app.surface_layer_of_panel(&panel).as_deref(), Some("A"), "pass {pass}: on, to its first layer");
        p.app.vfo_a_volume = 0.5;
        p.input("N4", "knob0", InputValue::Relative(1));
        assert_eq!(p.app.surface_layer_of_panel(&panel).as_deref(), Some("B"), "pass {pass}: on, it turns");
        assert_eq!(p.app.vfo_a_volume, 0.5, "pass {pass}: on, the knob's function waits");
    }
}

/// A carousel with the base as its first stop: turned from the base into its layers and back to
/// the base and no further, the base shown in its zone. Its press only takes it out of sight: the
/// panel stays in its layer, the knob does that layer's function and the zone is its own; pressed
/// again it is back where the panel is. Twice, and the choice is in the file.
#[test]
fn a_carousel_with_the_base_takes_the_base_as_its_first_stop() {
    let file = settings_file();
    let path = super::surface_screen::surface_file().unwrap();
    let mut p = Panel::new(&file, "carousel:n4pro:N4:knob0:on:A,B:base\nready:A\nready:B\nn4pro:N4:knob0:vfo_a_volume\nin:B:n4pro:N4:knob0:vfo_b_volume\n");
    p.app.surface_modules.push(("N4".into(), Module::N4Pro, true));
    let panel = p.app.surface_panel("N4");
    let carousel = |active| Some(Strip::Carousel { layers: vec!["Base".to_string(), "A".to_string(), "B".to_string()], active });
    for pass in 0..2 {
        p.app.surface_set_layer(&panel, None, "");
        assert_eq!(p.screen("N4", 10).strip, carousel(Some(0)), "pass {pass}: the base is its first stop");
        p.input("N4", "knob0", InputValue::Relative(-1));
        assert_eq!(p.app.surface_layer_of_panel(&panel), None, "pass {pass}: no further than the base");
        for layer in ["A", "B", "B"] {
            p.input("N4", "knob0", InputValue::Relative(1));
            assert_eq!(p.app.surface_layer_of_panel(&panel).as_deref(), Some(layer), "pass {pass}");
        }
        assert_eq!(p.screen("N4", 10).strip, carousel(Some(2)), "pass {pass}");
        // Out of sight: the layer stays, and the knob is B's own.
        p.input("N4", "knobpress0", InputValue::Press(true));
        assert!(std::fs::read_to_string(&path).unwrap().contains("carousel:n4pro:N4:knob0:off:A,B:base\n"), "pass {pass}: in the file");
        assert_eq!(p.app.surface_layer_of_panel(&panel).as_deref(), Some("B"), "pass {pass}: out of sight, the layer stays");
        assert_eq!(p.screen("N4", 10).strip, None, "pass {pass}: the zone is its own");
        p.app.vfo_b_volume = 0.5;
        p.input("N4", "knob0", InputValue::Relative(1));
        assert!(p.app.vfo_b_volume > 0.5, "pass {pass}: the knob does the layer's function");
        assert_eq!(p.app.surface_layer_of_panel(&panel).as_deref(), Some("B"));
        // Back in sight where the panel is, and turned back to the base.
        p.input("N4", "knobpress0", InputValue::Press(true));
        assert_eq!(p.app.surface_layer_of_panel(&panel).as_deref(), Some("B"), "pass {pass}: in sight, still B");
        assert_eq!(p.screen("N4", 10).strip, carousel(Some(2)), "pass {pass}");
        p.input("N4", "knob0", InputValue::Relative(-5));
        assert_eq!(p.app.surface_layer_of_panel(&panel), None, "pass {pass}: back to the base");
    }
}

/// A new layer goes into the carousel with a turn of its knob while its key is asked for: the
/// first one makes the carousel on the knob chosen on the tab, the next goes last, and the panel
/// goes to each new layer to set it up. The knob's press is refused with what it is, a turn of
/// another knob is not a key, and a press of a free key is still the layer's key. The rest of the
/// adding turn is taken as long as its clicks follow each other within `ADDING_TURN_ENDS`, however
/// long it lasts; another control ends it, and a key pressed then is chosen. Twice.
#[test]
fn a_new_layer_goes_into_the_carousel_with_a_turn() {
    use super::surface_screen::LearningKey;
    let file = settings_file();
    let path = super::surface_screen::surface_file().unwrap();
    let mut p = Panel::new(&file, "n4pro:N4:knob0:rx1_volume\nn4pro:N4:key0:rx1_audio\n");
    p.app.surface_modules.push(("N4".into(), Module::N4Pro, true));
    let panel = p.app.surface_panel("N4");
    p.app.surface_shown_panel = panel.clone();
    p.app.surface_carousel_knob.insert("N4".into(), "knob3".into());
    // The tab is drawn every frame while it learns; learning stops when it is not.
    let mut list: Vec<String> = Vec::new();
    for pass in 0..2 {
        // Its press is no key of a swap either, also before the carousel has a layer (pass 0).
        p.app.surface_learning_layer_key = Some(LearningKey::Swap(format!("W{pass}a"), format!("W{pass}b")));
        p.app.surface_window.shown = true;
        p.input("N4", "knobpress3", InputValue::Press(true));
        assert_eq!(p.app.surface_learn_note, rust_i18n::t!("screen_carousel_press").to_string(), "pass {pass}: a swap");
        assert!(p.app.surface_config.layer_keys.is_empty(), "pass {pass}: no swap key on the press");
        assert!(matches!(p.app.surface_learning_layer_key, Some(LearningKey::Swap(..))), "pass {pass}: still asked for");
        p.app.surface_learning_layer_key = None;
        for name in [format!("T{pass}a"), format!("T{pass}b")] {
            p.app.surface_learning_layer_key = Some(LearningKey::Layer(name.clone()));
            p.app.surface_window.shown = true;
            p.input("N4", "knobpress3", InputValue::Press(true));
            assert_eq!(p.app.surface_learn_note, rust_i18n::t!("screen_carousel_press").to_string(), "pass {pass} {name}: the press is the carousel's");
            p.app.surface_window.shown = true;
            p.input("N4", "knob0", InputValue::Relative(1));
            assert_eq!(p.app.surface_learn_note, rust_i18n::t!("screen_layer_key_hint").to_string(), "pass {pass} {name}: another knob");
            assert!(p.app.surface_learning_layer_key.is_some(), "pass {pass} {name}: still asked for");
            p.app.surface_window.shown = true;
            p.input("N4", "knob3", InputValue::Relative(-1));
            list.push(name.clone());
            assert!(p.app.surface_learning_layer_key.is_none(), "pass {pass} {name}: taken");
            assert_eq!(p.app.surface_config.carousel_of("N4").map(|c| c.layers.clone()), Some(list.clone()), "pass {pass} {name}: last in it");
            assert_eq!(p.app.surface_layer_of_panel(&panel).as_deref(), Some(name.as_str()), "pass {pass} {name}: the panel goes to it");
            // The rest of that turn, either way, is not a turn of the carousel.
            for step in [-1, -1, 1] {
                p.input("N4", "knob3", InputValue::Relative(step));
                assert_eq!(p.app.surface_layer_of_panel(&panel).as_deref(), Some(name.as_str()), "pass {pass} {name}: the rest of the turn");
            }
            // Clicks each within the limit of the last, together well over it: all of them taken.
            let gap = super::surface_screen::ADDING_TURN_ENDS * 3 / 4;
            for _ in 0..3 {
                if let Some(turn) = &mut p.app.surface_adding_turn {
                    turn.at -= gap;
                }
                p.input("N4", "knob3", InputValue::Relative(1));
                assert_eq!(p.app.surface_layer_of_panel(&panel).as_deref(), Some(name.as_str()), "pass {pass} {name}: a slow turn is still the rest");
            }
            assert!(p.app.surface_adding_turn.is_some(), "pass {pass} {name}: its clock goes from the last click");
            // Another control right after it ends the turn and does what it does: a key, which in
            // the layer being set up is chosen, and another knob.
            if name.ends_with('a') {
                p.input("N4", "key0", InputValue::Press(true));
                assert!(p.app.surface_adding_turn.is_none(), "pass {pass} {name}: a key ends it");
                assert_eq!(p.app.surface_setup_choice.get(&("N4".to_string(), "key0".to_string())), Some(&true), "pass {pass} {name}: and is chosen");
                p.input("N4", "key0", InputValue::Press(false));
            } else {
                p.input("N4", "knob0", InputValue::Relative(1));
                assert!(p.app.surface_adding_turn.is_none(), "pass {pass} {name}: another knob ends it");
            }
            // Once the knob rested, a turn is the carousel's again.
            if let Some(turn) = &mut p.app.surface_adding_turn {
                turn.at -= super::surface_screen::ADDING_TURN_ENDS;
            }
            p.input("N4", "knob3", InputValue::Relative(-1));
            let before = list.len().checked_sub(2).map(|i| list[i].clone()).unwrap_or_else(|| name.clone());
            assert_eq!(p.app.surface_layer_of_panel(&panel), Some(before), "pass {pass} {name}: a new turn turns it");
            assert!(p.app.surface_adding_turn.is_none());
            assert!(p.app.surface_config.layer_keys.is_empty(), "pass {pass} {name}: no key made");
            let line = format!("carousel:n4pro:N4:knob3:on:{}\n", list.join(","));
            assert!(std::fs::read_to_string(&path).unwrap().contains(&line), "pass {pass} {name}: in the file");
            p.app.surface_set_layer(&panel, None, "");
        }
        // A press of a free key is the layer's key, as before.
        let keyed = format!("K{pass}");
        p.app.surface_learning_layer_key = Some(LearningKey::Layer(keyed.clone()));
        p.app.surface_window.shown = true;
        p.input("N4", "key2", InputValue::Press(true));
        assert!(p.app.surface_config.layer_keys.iter().any(|k| k.target == keyed && k.control == "key2"), "pass {pass}: a key");
        p.app.surface_window.shown = true;
        p.input("N4", "key2", InputValue::Press(false));
        p.app.surface_config.layer_keys.clear();
        p.app.surface_set_layer(&panel, None, "");
    }
}

/// The rest of a turn that put a layer in a carousel is over when its module goes and when the
/// wizard opens, without a next input: back, the knob turns the carousel at once. Twice each.
#[test]
fn an_adding_turn_ends_with_its_module_or_the_wizard() {
    use super::surface_screen::LearningKey;
    let file = settings_file();
    let mut p = Panel::new(&file, "");
    let panel = |p: &Panel| p.app.surface_panel("N4");
    let n4 = SurfaceEvent::Appeared { serial: "N4".into(), module: Module::N4Pro, software_ok: true };
    for pass in 0..2 {
        for gone in [true, false] {
            let why = format!("pass {pass} gone {gone}");
            p.events.send(n4.clone()).unwrap();
            p.frame();
            p.app.surface_shown_panel = panel(&p);
            p.app.surface_carousel_knob.insert("N4".into(), "knob3".into());
            let name = format!("L{pass}{gone}");
            p.app.surface_learning_layer_key = Some(LearningKey::Layer(name.clone()));
            p.app.surface_window.shown = true;
            p.input("N4", "knob3", InputValue::Relative(1));
            assert!(p.app.surface_adding_turn.is_some(), "{why}: a turn being added");
            if gone {
                p.events.send(SurfaceEvent::Gone { serial: "N4".into() }).unwrap();
                p.frame();
            } else {
                p.app.wizard_state = Some(super::wizard::WizardState::new(String::new(), String::new()));
                p.app.frame_ptt_with(false, Instant::now());
                p.app.wizard_state = None;
            }
            assert!(p.app.surface_adding_turn.is_none(), "{why}: over");
            p.app.surface_set_layer(&panel(&p), None, "");
            p.app.surface_config = SurfaceConfig::default();
        }
    }
}

/// A strip with an RX1 meter on a zone in a layer: one picture behind the zones (`STRIP_SCREEN`)
/// with the S reading of RX1, and the SDR's power while it transmits; the zones cleared so that it
/// shows, but for a carousel's, which lies over it and which the meter is beside. In a layer without
/// it the picture is taken away and the zones are their own. With a carousel that has the base as
/// its first stop. Twice.
#[test]
fn the_strip_is_one_wide_meter_beside_the_carousel() {
    use sdr_remote_surface::n4pro::STRIP_SCREEN;
    use sdr_remote_surface::screen::ViewKind;
    let file = settings_file();
    let mut p = Panel::new(&file, "n4pro:N4:strip0:rx1_meter\nlayerkey:N4:key4:menu\nready:menu\nn4pro:N4:strip1:rx1_audio\ncarousel:n4pro:N4:knob3:off:menu:base\n");
    p.app.surface_modules.push(("N4".into(), Module::N4Pro, true));
    let panel = p.app.surface_panel("N4");
    let cleared = |p: &mut Panel| -> Vec<bool> { (10..14).map(|k| p.screen("N4", k).strip == Some(Strip::Clear)).collect() };
    let meter = |p: &mut Panel| -> Option<(u8, String, String)> {
        match p.screen("N4", STRIP_SCREEN).strip {
            Some(Strip::View { view: MeterView { kind: ViewKind::Meter(meter), .. }, beside }) => Some((beside, meter.title, meter.text)),
            _ => None,
        }
    };
    let s = sdr_remote_core::s_meter::text(-73.0);
    for pass in 0..2 {
        p.app.surface_set_layer(&panel, None, "");
        (p.app.smeter, p.app.smeter_tx) = (-73.0, false);
        assert_eq!(cleared(&mut p), [true; 4], "pass {pass}: the four zones cleared");
        assert_eq!(meter(&mut p), Some((0, "RX1".to_string(), s.clone())), "pass {pass}: over the whole strip");
        (p.app.smeter, p.app.smeter_tx) = (50.0, true);
        assert_eq!(meter(&mut p).map(|m| m.2), Some("TX  50W".to_string()), "pass {pass}: the power while it transmits");
        (p.app.smeter, p.app.smeter_tx) = (-73.0, false);
        // The carousel on knob 4 in sight: its zone shows it, the meter is beside it.
        p.input("N4", "knobpress3", InputValue::Press(true));
        assert_eq!(p.app.surface_layer_of_panel(&panel), None, "pass {pass}: still the base");
        assert_eq!(cleared(&mut p), [true, true, true, false], "pass {pass}");
        assert!(matches!(p.screen("N4", 13).strip, Some(Strip::Carousel { active: Some(0), .. })), "pass {pass}: on the base");
        assert_eq!(meter(&mut p).map(|m| m.0), Some(1 << 3), "pass {pass}: beside the carousel");
        // In a layer without the line the picture is taken away and the zones are their own.
        p.press("N4", "key4");
        assert_eq!(cleared(&mut p), [false; 4], "pass {pass}: not in the layer menu");
        assert_eq!(p.screen("N4", STRIP_SCREEN), ScreenContent::blank(), "pass {pass}: the strip taken away");
        assert!(matches!(p.screen("N4", 13).strip, Some(Strip::Carousel { active: Some(1), .. })), "pass {pass}");
        p.input("N4", "knobpress3", InputValue::Press(true));
        p.app.surface_set_layer(&panel, None, "");
        assert_eq!(cleared(&mut p), [true; 4], "pass {pass}: out of sight, four again");
        assert_eq!(meter(&mut p).map(|m| m.0), Some(0), "pass {pass}");
    }
}

/// A zone of the strip that takes its own tap under the meter (a layer key, the way back) stays a
/// zone in sight beside the meter, as a carousel's does: not cleared, the meter beside it, and a tap
/// on it does what it is; a tap on the others goes to the meter. Twice.
#[test]
fn a_zone_with_a_tap_of_its_own_stays_in_sight_beside_the_meter() {
    use sdr_remote_surface::n4pro::STRIP_SCREEN;
    let file = settings_file();
    let mut p = Panel::new(&file, "n4pro:N4:strip0:rx1_meter\nlayerkey:N4:strip2:menu\nin:menu:n4pro:N4:strip0:rx1_meter\nback:menu:N4:strip3\nready:menu:N4\n");
    p.app.surface_modules.push(("N4".into(), Module::N4Pro, true));
    let panel = p.app.surface_panel("N4");
    let cleared = |p: &mut Panel| -> Vec<bool> { (10..14).map(|k| p.screen("N4", k).strip == Some(Strip::Clear)).collect() };
    let beside = |p: &mut Panel| match p.screen("N4", STRIP_SCREEN).strip {
        Some(Strip::View { beside, .. }) => Some(beside),
        _ => None,
    };
    for pass in 0..2 {
        p.app.surface_set_layer(&panel, None, "");
        (p.app.smeter, p.app.smeter_tx) = (-73.0, false);
        assert_eq!(cleared(&mut p), [true, true, false, true], "pass {pass}: the layer key's zone in sight");
        assert!(p.screen("N4", 12) != ScreenContent::blank(), "pass {pass}: it shows its key");
        assert_eq!(beside(&mut p), Some(1 << 2), "pass {pass}: the meter beside it");
        let view = |p: &Panel| p.app.surface_config.view_of("N4", "strip0", None);
        let before = view(&p);
        p.press("N4", "strip1");
        assert_eq!(p.app.surface_layer_of_panel(&panel), None, "pass {pass}: a tap beside it is the meter's");
        let next = [Some(sdr_remote_surface::mapping::View::Spectrum), Some(sdr_remote_surface::mapping::View::Waterfall)][pass];
        assert_eq!(view(&p), next, "pass {pass}: the meter went to its next view (from {before:?})");
        let before = view(&p);
        p.press("N4", "strip2");
        assert_eq!(view(&p), before, "pass {pass}: the layer key's tap is not the meter's");
        assert_eq!(p.app.surface_layer_of_panel(&panel).as_deref(), Some("menu"), "pass {pass}: the layer key does what it is");
        assert_eq!(cleared(&mut p), [true, true, true, false], "pass {pass}: in menu the way back in sight");
        assert_eq!(beside(&mut p), Some(1 << 3), "pass {pass}");
        p.press("N4", "strip3");
        assert_eq!(p.app.surface_layer_of_panel(&panel), None, "pass {pass}: and back");
    }
}

/// What the strip's meter says is what the desktop's bar says: where RX1 is and the share where
/// S9 is, below S9 and above it; a peak held after the reading drops; the SDR's power with the
/// SWR in the desktop's colours (white, orange from 2, red from 3), another client's TX in orange;
/// a transmission and a new session each end the peak, the carousel staying in its layer. Another
/// client's transmission alone ends it too, and so does one made while a layer without the meter
/// was on. Twice.
#[test]
fn the_strip_meter_says_what_the_desktop_bar_says() {
    use sdr_remote_core::s_meter::scale;
    use sdr_remote_surface::n4pro::STRIP_SCREEN;
    use sdr_remote_surface::screen::{BarFill, BarMeter, ViewKind};
    let file = settings_file();
    let mut p = Panel::new(&file, "n4pro:N4:strip1:rx1_meter\nin:A:n4pro:N4:strip1:rx1_meter\nready:A\nready:B\ncarousel:n4pro:N4:knob0:on:A,B\n");
    p.app.surface_modules.push(("N4".into(), Module::N4Pro, true));
    let panel = p.app.surface_panel("N4");
    let meter = |p: &mut Panel| -> BarMeter {
        match p.screen("N4", STRIP_SCREEN).strip {
            Some(Strip::View { view: MeterView { kind: ViewKind::Meter(meter), .. }, .. }) => meter,
            other => panic!("no meter: {other:?}"),
        }
    };
    let at = |dbm: f32| (scale::share_of_dbm(dbm) * 100.0).round() / 100.0;
    for pass in 0..2 {
        p.app.surface_set_layer(&panel, Some("A".into()), "");
        (p.app.smeter_tx, p.app.other_tx, p.app.thetis_swr_x100) = (false, false, 100);
        p.app.smeter = -100.0;
        let m = meter(&mut p);
        assert_eq!((m.share, m.fill.clone(), m.text.as_str()), (at(-100.0), BarFill::GreenRed { red_from: scale::S9_SHARE }, sdr_remote_core::s_meter::text(-100.0).as_str()), "pass {pass}: below S9");
        assert_eq!(m.marks.len(), 15, "pass {pass}: the desktop's marks");
        // Where they are and what they say: as the desktop's scale, S9 above the bar, +20 under it.
        let mark = |label: &str| m.marks.iter().find(|k| k.label == label).map(|k| (k.share, k.below)).unwrap_or_else(|| panic!("{label}"));
        for t in scale::ticks().iter().filter(|t| !t.label.is_empty()) {
            assert_eq!(mark(t.label), (t.share, t.over_s9), "pass {pass}: {}", t.label);
        }
        assert_eq!(mark("9").0, scale::S9_SHARE, "pass {pass}: S9 where its colour turns");
        p.app.smeter = -53.0;
        assert_eq!(meter(&mut p).share, at(-53.0), "pass {pass}: above S9");
        assert!(at(-53.0) > scale::S9_SHARE);
        p.app.smeter = -100.0;
        let m = meter(&mut p);
        assert_eq!((m.share, m.peak), (at(-100.0), Some(at(-53.0))), "pass {pass}: the peak held after a drop");
        // Its own TX, with the SWR coloured as on the desktop.
        (p.app.smeter, p.app.smeter_tx) = (50.0, true);
        for (swr, text, colour) in [
            (100u16, "TX  50W", [255, 255, 255]),
            (150, "TX  50W  SWR 1.50", [255, 255, 255]),
            (200, "TX  50W  SWR 2.00", [255, 255, 255]),
            (201, "TX  50W  SWR 2.01", [255, 170, 40]),
            (250, "TX  50W  SWR 2.50", [255, 170, 40]),
            (300, "TX  50W  SWR 3.00", [255, 170, 40]),
            (301, "TX  50W  SWR 3.01", [255, 80, 80]),
            (350, "TX  50W  SWR 3.50", [255, 80, 80]),
        ] {
            p.app.thetis_swr_x100 = swr;
            let m = meter(&mut p);
            assert_eq!((m.text.as_str(), m.text_colour, m.fill, m.share, m.peak), (text, colour, BarFill::One([220, 30, 30]), 0.5, None), "pass {pass}: SWR {swr}");
            let watts: Vec<(String, f32)> = m.marks.iter().map(|k| (k.label.clone(), k.share)).collect();
            assert_eq!(watts, [25, 50, 75, 100].map(|w| (format!("{w}W"), w as f32 / 100.0)), "pass {pass}: the watts above the bar");
        }
        // Another client's TX.
        (p.app.smeter_tx, p.app.other_tx) = (false, true);
        let m = meter(&mut p);
        assert_eq!((m.text.as_str(), m.fill), ("TX in use  50 W", BarFill::One([204, 119, 0])), "pass {pass}");
        // Back on receive: the peak of before the transmission is gone.
        (p.app.other_tx, p.app.thetis_swr_x100, p.app.smeter) = (false, 100, -100.0);
        assert_eq!(meter(&mut p).peak, Some(at(-100.0)), "pass {pass}: a transmission ends the peak");
        // A new session: the peak of the last one is gone, the carousel stays where it is.
        p.app.smeter = -53.0;
        assert_eq!(meter(&mut p).peak, Some(at(-53.0)));
        p.app.surface_memory.new_session();
        p.app.smeter = -100.0;
        assert_eq!(meter(&mut p).peak, Some(at(-100.0)), "pass {pass}: a new session ends the peak");
        assert_eq!(p.app.surface_layer_of_panel(&panel).as_deref(), Some("A"), "pass {pass}: the carousel's layer stays");
        // Another client's transmission, with none of its own before it.
        p.app.smeter = -53.0;
        assert_eq!(meter(&mut p).peak, Some(at(-53.0)));
        p.app.other_tx = true;
        p.frame();
        (p.app.other_tx, p.app.smeter) = (false, -100.0);
        assert_eq!(meter(&mut p).peak, Some(at(-100.0)), "pass {pass}: another client's transmission ends the peak");
        // A transmission while a layer without the meter is on, and back within the hold.
        p.app.smeter = -53.0;
        assert_eq!(meter(&mut p).peak, Some(at(-53.0)));
        p.app.surface_set_layer(&panel, Some("B".into()), "");
        p.frame();
        assert!(!matches!(p.screen("N4", STRIP_SCREEN).strip, Some(Strip::View { .. })), "pass {pass}: B shows no meter");
        (p.app.smeter, p.app.smeter_tx) = (50.0, true);
        p.frame();
        (p.app.smeter, p.app.smeter_tx) = (-100.0, false);
        p.frame();
        p.app.surface_set_layer(&panel, Some("A".into()), "");
        assert_eq!(meter(&mut p).peak, Some(at(-100.0)), "pass {pass}: the transmission out of sight ended it too");
    }
}

/// A new session ends the holds of changes made here before it began, and keeps those made since,
/// before the frame that sees it: the same rule as the app's (`kept_in_new_session`). For each
/// hold the desktop keeps, twice.
#[test]
fn a_change_made_since_the_session_began_keeps_its_hold_on_the_desktop() {
    use sdr_remote_logic::state::RadioState;
    let file = settings_file();
    let mut p = Panel::new(&file, "");
    let (tx, rx) = tokio::sync::watch::channel(RadioState::default());
    p.app.state_rx = rx;
    let mut there = RadioState::default();
    there.connected = true;
    (there.frequency_hz, there.yaesu_connected, there.yaesu_rf_gain) = (3_600_000, true, 20);
    let stamp = |p: &mut Panel, at: Instant| {
        let a = &mut p.app;
        (a.tci_control_changed_at, a.filter_changed_at, a.rx2_filter_changed_at) = (Some(at), Some(at), Some(at));
        (a.yaesu_control_changed_at, a.yaesu2_control_changed_at) = (Some(at), Some(at));
        (a.yaesu_power_pending, a.yaesu_power_pending_at, a.yaesu2_power_pending, a.yaesu2_power_pending_at) = (Some(10), Some(at), Some(20), Some(at));
        (a.pending_freq, a.pending_freq_at, a.rx2_pending_freq, a.rx2_pending_freq_at) = (Some(7_100_000), Some(at), Some(7_200_000), Some(at));
        (a.frequency_hz, a.yaesu_rf_gain) = (7_100_000, 55);
        (a.yaesu_pending_freq, a.yaesu_pending_freq_at, a.yaesu2_pending_freq, a.yaesu2_pending_freq_at) = (Some(14_100_000), Some(at), Some(14_200_000), Some(at));
    };
    let stamps = |p: &Panel| {
        let a = &p.app;
        [
            a.tci_control_changed_at,
            a.filter_changed_at,
            a.rx2_filter_changed_at,
            a.yaesu_control_changed_at,
            a.yaesu2_control_changed_at,
            a.yaesu_power_pending_at.filter(|_| a.yaesu_power_pending.is_some()),
            a.yaesu2_power_pending_at.filter(|_| a.yaesu2_power_pending.is_some()),
            a.pending_freq_at.filter(|_| a.pending_freq.is_some()),
            a.rx2_pending_freq_at.filter(|_| a.rx2_pending_freq.is_some()),
            a.yaesu_pending_freq_at.filter(|_| a.yaesu_pending_freq.is_some()),
            a.yaesu2_pending_freq_at.filter(|_| a.yaesu2_pending_freq.is_some()),
        ]
    };
    for pass in 0..2 {
        // Made before the session began: gone with it.
        let before = Instant::now();
        stamp(&mut p, before);
        there.session_generation += 1;
        there.session_started_at = Some(before + Duration::from_millis(1));
        tx.send(there.clone()).unwrap();
        p.app.sync_state();
        assert_eq!(stamps(&p)[..5], [None; 5], "pass {pass}: the holds made before");
        assert_eq!(stamps(&p)[5..], [None; 6], "pass {pass}: the values waiting from before");
        let a = &p.app;
        assert_eq!(
            (a.yaesu_power_pending, a.yaesu2_power_pending, a.pending_freq, a.rx2_pending_freq, a.yaesu_pending_freq, a.yaesu2_pending_freq),
            (None, None, None, None, None, None),
            "pass {pass}: no value waits without its stamp"
        );
        assert_eq!((p.app.frequency_hz, p.app.yaesu_rf_gain), (there.frequency_hz, u16::from(there.yaesu_rf_gain)), "pass {pass}: the server's");
        // Made since it began, before the frame that sees it: kept.
        there.session_generation += 1;
        there.session_started_at = Some(Instant::now());
        let since = Instant::now() + Duration::from_millis(1);
        stamp(&mut p, since);
        tx.send(there.clone()).unwrap();
        p.app.sync_state();
        let kept = stamps(&p);
        assert!(kept.iter().all(|s| s.is_some()), "pass {pass}: made since it began: {kept:?}");
        assert_eq!((p.app.frequency_hz, p.app.yaesu_rf_gain), (7_100_000, 55), "pass {pass}: held against the server");
        // Made at the very moment it began: of this session too (the edge belongs to it).
        let edge = Instant::now();
        there.session_generation += 1;
        there.session_started_at = Some(edge);
        stamp(&mut p, edge);
        tx.send(there.clone()).unwrap();
        p.app.sync_state();
        let kept = stamps(&p);
        assert!(kept.iter().all(|s| s.is_some()), "pass {pass}: made at its start: {kept:?}");
    }
}

/// A new session lets the panels forget what they held of the last one, through the one shared
/// place (`panel_frame::new_session`): a tuner setting turned and not yet sent never goes out, a
/// tune asked for and an Ultrabeam frequency chosen are gone, and so are a strip's peak and the
/// loudest levels. RX1's spectrum of the last session, still fresh, is no new one in this; this
/// session's first is taken also when its sequence is the last one's. Twice, with the frames after it.
#[test]
fn a_new_session_lets_the_panels_forget_the_last() {
    use sdr_remote_logic::state::RadioState;
    let file = settings_file();
    let mut p = Panel::new(&file, "masterhub:K1:knob0:tuner_threshold\n");
    let (tx, rx) = tokio::sync::watch::channel(RadioState::default());
    p.app.state_rx = rx;
    let mut there = RadioState::default();
    there.connected = true;
    for pass in 0..2 {
        // The station as the test has it (the bare state of the session before took it away).
        live(&mut p.app);
        p.app.tuner_edit = None;
        p.turn("knob0", 1);
        assert!(p.app.tuner_edit.is_some() && p.app.surface_tuner_turned_at.is_some(), "pass {pass}: turned, not sent");
        assert_eq!(p.sent(), Vec::<String>::new(), "pass {pass}");
        p.app.surface_tune_asked_at = Some(Instant::now());
        p.app.ub_chosen = Some((14_100, Instant::now()));
        p.app.surface_memory.peaks.set(sdr_remote_surface::Receiver::Rx1, -60.0);
        p.app.surface_memory.peaks.set(sdr_remote_surface::Receiver::Rx2, -60.0);
        // RX2's and VRX1's last spectra, just come.
        p.app.rx2_spectrum.ingest(super::channel_spectrum::SpectrumSnapshot { channel: super::channel_spectrum::ChannelId::Rx2, bins: vec![7; 100], center_hz: 7_100_000, span_hz: 48_000, sequence: 42 });
        p.app.vrx1_spectrum.ingest(super::channel_spectrum::SpectrumSnapshot { channel: super::channel_spectrum::ChannelId::Vrx1, bins: vec![7; 100], center_hz: 14_200_000, span_hz: 12_000, sequence: 42 });
        p.app.surface_levels.take(|_| Some((0.9, false)), Instant::now());
        assert!(!p.app.surface_levels.is_empty(), "pass {pass}: a level held");
        // The last session's spectrum, just come.
        (p.app.spectrum_bins, p.app.last_spectrum_seq, p.app.spectrum_bins_at) = (vec![7; 100], 42, Some(Instant::now()));
        there.spectrum_bins.clear();
        there.spectrum_sequence = 0;
        // The tuners and the Ultrabeam are still there: what forgets is the session, not their going.
        there.tuners_live = p.app.tuners_live.clone();
        there.ub_connected = true;
        there.session_generation += 1;
        there.session_started_at = Some(Instant::now());
        tx.send(there.clone()).unwrap();
        p.app.sync_state();
        let a = &p.app;
        assert_eq!((a.tuner_edit.is_some(), a.surface_tuner_turned_at, a.surface_tune_asked_at, a.ub_chosen), (false, None, None, None), "pass {pass}");
        assert!(a.surface_memory.peaks.of(sdr_remote_surface::Receiver::Rx1).is_none() && a.surface_memory.peaks.of(sdr_remote_surface::Receiver::Rx2).is_none(), "pass {pass}");
        assert!(a.rx2_spectrum.age().is_none() && a.vrx1_spectrum.age().is_none(), "pass {pass}: RX2's and VRX1's are no new ones either");
        assert!(a.surface_levels.is_empty(), "pass {pass}: the levels");
        assert_eq!(a.spectrum_bins_at, None, "pass {pass}: the last session's spectrum is no new one");
        // This session's first spectrum, with the last one's sequence.
        there.spectrum_bins = vec![9; 100];
        there.spectrum_sequence = 42;
        (there.rx2_spectrum_bins, there.rx2_spectrum_sequence) = (vec![9; 100], 42);
        (there.vrx1_extracted_bins, there.vrx1_extracted_sequence) = (vec![9; 100], 42);
        tx.send(there.clone()).unwrap();
        p.app.sync_state();
        assert_eq!((p.app.spectrum_bins[0], p.app.spectrum_bins_at.is_some()), (9, true), "pass {pass}: taken");
        assert_eq!((p.app.rx2_spectrum.bins()[0], p.app.rx2_spectrum.age().is_some()), (9, true), "pass {pass}: RX2's taken");
        assert_eq!((p.app.vrx1_spectrum.bins()[0], p.app.vrx1_spectrum.age().is_some()), (9, true), "pass {pass}: VRX1's taken");
        (there.rx2_spectrum_bins, there.vrx1_extracted_bins) = (Vec::new(), Vec::new());
        // The turned setting never goes out, however long after.
        p.app.surface_tuner_turned_at = None;
        p.frame();
        p.frame();
        assert!(!p.sent().iter().any(|c| c.contains("Threshold")), "pass {pass}: nothing of the last session");
    }
}

/// The app's panel fields (`radio_fields`) and the desktop's are made from the same server state the
/// same way: every field both take from the server, compared after one poll of a state where each
/// such field has a value of its own. A field the app takes elsewhere is named with its reason; a
/// new field fails here until it is in one of the two. Twice, the second time with other values.
#[test]
fn the_app_reads_the_server_state_as_the_desktop_does() {
    use sdr_remote_logic::held_fields::PanelHeld;
    use sdr_remote_logic::radio_fields::{PhoneLocal, RadioFields};
    use sdr_remote_logic::state::RadioState;
    // Not from the server on one of the two sides, each with why.
    const ELSEWHERE: &[&str] = &[
        // What the app takes from its own screens or the panels remember themselves.
        "spectrum_pan", "tx_gain", "vfo_a_volume", "vfo_b_volume", "yaesu_volume", "yaesu2_volume",
        "yaesu_enabled", "yaesu2_enabled", "freq_step_index", "midi_encoder_hz", "midi_last_dir_a",
        "midi_last_dir_b", "surface_rotor_target", "surface_tune_asked_at", "ub_chosen",
        "surface_amplitec_in_use", "surface_tuner_turned_at", "surface_ub_element", "tuner_edit",
        // The PTT, kept on each side by itself.
        "ptt", "yaesu_ptt_last_sent",
        // What the app does not have (`phone_lacks`).
        "allow_zoom_below_2x", "spectrum_range_db", "spectrum_ref_db", "spectrum_zoom", "waterfall_contrast",
        "rx2_spectrum_pan", "rx2_spectrum_range_db", "rx2_spectrum_ref_db", "rx2_spectrum_zoom",
        "rx2_waterfall_contrast", "vrx1_volume", "vrx2_volume", "vrx1_enabled", "vrx1_filter_high_hz",
        "vrx1_filter_low_hz", "vrx1_freq_hz", "vrx1_mode", "vrx1_range_db", "vrx1_ref_db",
        "vrx1_spectrum_zoom", "vrx2_enabled", "vrx2_filter_high_hz", "vrx2_filter_low_hz", "vrx2_freq_hz",
        "vrx2_mode", "vrx2_range_db", "vrx2_ref_db", "vrx2_spectrum_zoom",
        // A hold's stamp: the moment, not the server's value.
        "tci_control_changed_at", "filter_changed_at", "rx2_filter_changed_at", "yaesu_control_changed_at",
        "yaesu2_control_changed_at", "yaesu_power_pending", "yaesu_power_pending_at",
        "yaesu2_power_pending", "yaesu2_power_pending_at",
        // The desktop keeps the radio's own mic gain as set from here; the app takes the server's.
        "yaesu_radio_mic_gain", "yaesu2_radio_mic_gain",
    ];
    let file = settings_file();
    let mut p = Panel::new(&file, "");
    let (tx, rx) = tokio::sync::watch::channel(RadioState::default());
    p.app.state_rx = rx;
    let mut phone = RadioFields::default();
    let mut held = PanelHeld::default();
    for k in 1..=2u16 {
        let mut s = RadioState::default();
        let (k8, k32, k64) = (k as u8, i32::from(k), u64::from(k));
        s.connected = true;
        s.session_generation = 1;
        (s.yaesu_connected, s.yaesu2_connected) = (true, true);
        (s.frequency_hz, s.mode, s.filter_low_hz, s.filter_high_hz) = (7_000_000 + k64, k8, 100 * k32, 2_000 + k32);
        (s.frequency_rx2_hz, s.mode_rx2, s.filter_rx2_low_hz, s.filter_rx2_high_hz) = (14_000_000 + k64, k8 + 1, 200 * k32, 3_000 + k32);
        (s.smeter_rx2, s.smeter, s.smeter_tx) = (f32::from(k) + 0.5, f32::from(k) + 1.5, k == 2);
        (s.anf_on, s.rx2_anf_on, s.power_on, s.vfo_sync) = (k == 1, k == 2, k == 1, k == 2);
        (s.tuner_state, s.ub_connected, s.ub_direction) = (k8, k == 1, k8);
        (s.yaesu_freq_a, s.yaesu2_freq_a) = (144_000_000 + k64, 432_000_000 + k64);
        (s.yaesu_mode, s.yaesu2_mode) = (k8 + 2, k8 + 3);
        (s.yaesu_rf_gain, s.yaesu2_rf_gain, s.yaesu_squelch, s.yaesu2_squelch) = (10 + k8, 20 + k8, 30 + k8, 40 + k8);
        (s.yaesu_tx_power, s.yaesu2_tx_power, s.yaesu_tx_power_max, s.yaesu2_tx_power_max) = (50 + k8, 5 + k8, 100, 50);
        (s.yaesu_feature_toggles, s.yaesu2_feature_toggles) = (u32::from(k) << 3, u32::from(k) << 5);
        s.yaesu_feature_levels[2] = 7 + k8;
        s.yaesu2_feature_levels[4] = 9 + k8;
        (s.yaesu_scan, s.yaesu_split, s.yaesu_vfo_select) = (k == 1, k == 2, k8);
        (s.amplitec_connected, s.amplitec_switch_a, s.amplitec_switch_b, s.amplitec_b_on_air) = (true, k8, k8 + 1, k == 1);
        (s.playing, s.recording, s.rx1_enabled, s.rx2_enabled, s.rx2_present) = (k == 1, k == 2, k == 1, k == 2, true);
        (s.server_signed_agc_gain, s.thetis_configured) = (k == 1, k == 2);
        // The first time the server has not said the volume yet: both keep what they had.
        (s.rx_volume_synced, s.rx_af_gain) = (k == 2, 30 + k8);
        (s.rx2_heard, s.yaesu_heard, s.yaesu2_heard) = (k == 1, true, k == 2);
        (s.agc_mode, s.agc_gain, s.rit_enable, s.rit_offset, s.rx_balance) = (k8, 40 + i16::from(k8), k == 1, -i16::from(k8), 10 + k as i8);
        (s.rx2_agc_mode, s.rx2_sql_level, s.cw_keyer_speed, s.tune_drive, s.mon_volume) = (k8 + 1, 20 + k8, 25 + k8, 30 + k8, -(k as i8));
        (s.rf2k_operate, s.rotor_angle_x10, s.nr_level, s.drive_level) = (k == 1, 900 * k, k8, 50 + k8);
        s.rf2k_error_state = k8;
        tx.send(s.clone()).unwrap();
        p.app.sync_state();
        held.follow(&s, Instant::now() + Duration::from_secs(10));
        phone.take(&s, &held, &PhoneLocal::default());
        let d: &dyn sdr_remote_logic::radio_state::RadioView = &p.app;
        let ph: &dyn sdr_remote_logic::radio_state::RadioView = &phone;
        let (mut compared, mut elsewhere) = (0, 0);
        macro_rules! compare {
            ($(($get:ident $(, $set:ident)?): $t:ty),* $(,)?) => {
                $(
                    let name = stringify!($get);
                    if ELSEWHERE.contains(&name) {
                        elsewhere += 1;
                    } else if name == "rx_volume" && !s.rx_volume_synced {
                        // Until the server says it the desktop shows its saved volume; the app,
                        // which keeps none here, what it had.
                        assert_eq!(ph.rx_volume(), 0.0, "pass {k}: nothing made up");
                        compared += 1;
                    } else {
                        assert_eq!(d.$get(), ph.$get(), "{name}, pass {k}");
                        compared += 1;
                    }
                )*
            };
        }
        sdr_remote_logic::with_all_radio_fields!(compare);
        assert_eq!(elsewhere, ELSEWHERE.len(), "every name of the list is a field");
        assert_eq!(compared, 122, "the fields both take from the server");
        for f in sdr_remote_surface::RadioFunction::ALL.iter().copied() {
            assert!(!d.front_end_lacks(f), "the desktop has {f:?}");
        }
    }
}

/// A key with a meter that a knob's Ultrabeam choice is shown on keeps its meter in sight, and a
/// press on it only moves its view: the choice is confirmed nowhere. So is the press of a dial that
/// is a meter, with a choice made with its own turn. Twice.
#[test]
fn a_press_on_a_meter_never_confirms_an_ultrabeam_choice() {
    let file = settings_file();
    let mut p = Panel::new(
        &file,
        "option:layered_displays:1\nmasterhub:K1:knob0:ultrabeam_step\ndisplay:K1:knob0:P1:key0\nmasterhub:P1:key0:rx1_meter\n\
         masterhub:D1:dial:ultrabeam_step\nmasterhub:D1:dialpress:rx1_meter\n",
    );
    let view = |p: &Panel, m: &str, c: &str| p.app.surface_config.view_of(m, c, None);
    let to_the_antenna = |p: &mut Panel| p.sent().into_iter().filter(|c| c.starts_with("Ub")).collect::<Vec<_>>();
    for pass in 0..2 {
        p.app.ub_frequency_khz = 14_200;
        p.turn("knob0", 2);
        assert!(p.app.ub_chosen.is_some(), "pass {pass}: a choice");
        assert!(p.screen("P1", 0).meter.is_some(), "pass {pass}: the meter in sight");
        let before = view(&p, "P1", "key0");
        p.press("P1", "key0");
        assert_eq!(to_the_antenna(&mut p), Vec::<String>::new(), "pass {pass}: nothing to the Ultrabeam");
        assert_ne!(view(&p, "P1", "key0"), before, "pass {pass}: the view moved");
        p.app.ub_chosen = None;
        p.input("D1", "dial", InputValue::Relative(2));
        assert!(p.app.ub_chosen.is_some(), "pass {pass}: the dial's choice");
        assert!(p.screen("D1", 0).meter.is_some(), "pass {pass}: the dial shows its meter");
        let before = view(&p, "D1", "dialpress");
        p.press("D1", "dialpress");
        assert_eq!(to_the_antenna(&mut p), Vec::<String>::new(), "pass {pass}: the dial's press neither");
        assert_ne!(view(&p, "D1", "dialpress"), before, "pass {pass}: its view moved");
        p.app.ub_chosen = None;
    }
}

/// A zone of the strip that stays in sight, here the key to a layer and its way back, keeps its own
/// tap under a meter, in the base and in the layer; another zone goes to the meter. Twice.
#[test]
fn a_layer_key_on_the_strip_keeps_its_tap_under_a_meter() {
    let file = settings_file();
    let mut p = Panel::new(&file, "layerkey:N4:strip2:A\nready:A\nn4pro:N4:strip1:rx1_meter\nin:A:n4pro:N4:strip1:rx1_meter\n");
    p.app.surface_modules.push(("N4".into(), Module::N4Pro, true));
    let panel = p.app.surface_panel("N4");
    let view = |p: &Panel, layer: Option<&str>| p.app.surface_config.view_of("N4", "strip1", layer);
    for pass in 0..2 {
        let before = view(&p, None);
        p.press("N4", "strip2");
        assert_eq!((p.app.surface_layer_of_panel(&panel).as_deref(), view(&p, None)), (Some("A"), before), "pass {pass}: into A");
        p.press("N4", "strip0");
        assert_ne!(view(&p, Some("A")), before, "pass {pass}: another zone goes to the meter");
        p.press("N4", "strip2");
        assert_eq!(p.app.surface_layer_of_panel(&panel), None, "pass {pass}: and back out");
    }
}

/// A meter on the screen of a group's member that works now: the member shows there and takes the
/// press, as it does over any key; with the group off the meter is back. Twice.
#[test]
fn a_member_shown_on_a_meter_goes_first() {
    let file = settings_file();
    let mut p = Panel::new(&file, "group:Vol:P1:key1\nmember:Vol:K1:knob0:P1:key5:rx1_volume\nmasterhub:P1:key5:rx1_meter\n");
    let view = |p: &Panel| p.app.surface_config.view_of("P1", "key5", None);
    for pass in 0..2 {
        assert!(p.screen("P1", 5).meter.is_some(), "pass {pass}: the meter");
        p.press("P1", "key1");
        assert!(p.app.surface_groups_on.is_on("Vol"), "pass {pass}: the group on");
        assert!(p.screen("P1", 5).meter.is_none(), "pass {pass}: the member there");
        let before = view(&p);
        p.press("P1", "key5");
        assert_eq!(view(&p), before, "pass {pass}: the press is not the meter's");
        p.press("P1", "key1");
        assert!(p.screen("P1", 5).meter.is_some(), "pass {pass}: the meter back");
    }
}

/// A layer being set up shows no meter, so its meter asks for no spectrum; the same layer once it
/// is ready does. Twice.
#[test]
fn a_meter_in_a_layer_being_set_up_asks_for_nothing() {
    let file = settings_file();
    let mut p = Panel::new(&file, "layerkey:P1:key4:menu\nin:menu:masterhub:P1:key0:rx1_meter\nin:menu:view:P1:key0:spectrum\n");
    let panel = p.app.surface_panel("P1");
    for pass in 0..2 {
        p.press("P1", "key4");
        p.frame();
        assert_eq!(sdr_remote_logic::panel_input::PanelHost::panel_setup_layer(&p.app, &panel).as_deref(), Some("menu"), "pass {pass}: set up");
        assert!(p.screen("P1", 0).meter.is_none(), "pass {pass}: no meter while set up");
        assert!(!p.app.rx1_spectrum_wanted(), "pass {pass}: and no spectrum for it");
        p.press("P1", "key4");
        assert!(p.app.surface_config.set_ready("menu", &|_| true));
        p.app.surface_set_layer(&panel, Some("menu".into()), "");
        p.frame();
        assert!(p.app.rx1_spectrum_wanted(), "pass {pass}: once ready it asks");
        p.app.surface_set_layer(&panel, None, "");
        p.app.surface_config = sdr_remote_surface::mapping::SurfaceConfig::parse("layerkey:P1:key4:menu\nin:menu:masterhub:P1:key0:rx1_meter\nin:menu:view:P1:key0:spectrum\n").0;
        p.frame();
    }
}

/// VRX1's and VRX2's meters side by side, both with a spectrum of their own: each shows its own,
/// through the server state as it comes (`sync_state`), on its own scale; a row more for VRX1 is a
/// row more on VRX1's waterfall only; and a new session leaves both without one until each sends its
/// first. Twice.
#[test]
fn vrx1_and_vrx2_each_show_their_own_spectrum() {
    use sdr_remote_logic::state::RadioState;
    use sdr_remote_surface::screen::ViewKind;
    let file = settings_file();
    let mut p = Panel::new(&file, "masterhub:P1:key0:vrx1_meter\nview:P1:key0:spectrum\nmasterhub:P1:key1:vrx2_meter\nview:P1:key1:spectrum\n");
    let (tx, rx) = tokio::sync::watch::channel(RadioState::default());
    p.app.state_rx = rx;
    let packed = |db: f32| ((db - sdr_remote_core::SPECTRUM_PACK_FLOOR_DB) / sdr_remote_core::SPECTRUM_PACK_RANGE_DB * sdr_remote_core::SPECTRUM_PACK_MAX).round() as u16;
    let kind = |p: &mut Panel, key: u8| p.screen("P1", key).meter.map(|m| m.kind);
    let rows = |p: &mut Panel, key: u8| match kind(p, key) {
        Some(ViewKind::Waterfall(rows)) => rows.iter().filter(|r| !r.is_empty()).count(),
        other => panic!("a waterfall: {other:?}"),
    };
    let mut there = RadioState::default();
    there.connected = true;
    for pass in 0..2 {
        live(&mut p.app);
        (p.app.vrx1_high_res_spectrum, p.app.vrx2_high_res_spectrum, p.app.vrx1_auto_ref, p.app.vrx2_auto_ref) = (true, true, false, false);
        (p.app.vrx1_ref_db, p.app.vrx1_range_db, p.app.vrx2_ref_db, p.app.vrx2_range_db) = (-40.0, 100.0, -20.0, 100.0);
        p.app.surface_config.set_view(None, "P1", "key0", sdr_remote_surface::mapping::View::Spectrum);
        p.app.surface_config.set_view(None, "P1", "key1", sdr_remote_surface::mapping::View::Spectrum);
        (there.vrx1_extracted_bins, there.vrx1_extracted_center_hz, there.vrx1_extracted_span_hz, there.vrx1_extracted_sequence) = (vec![packed(-40.0); 800], 14_200_000, 12_000, 1);
        (there.vrx2_extracted_bins, there.vrx2_extracted_center_hz, there.vrx2_extracted_span_hz, there.vrx2_extracted_sequence) = (vec![packed(-140.0); 800], 7_100_000, 12_000, 1);
        tx.send(there.clone()).unwrap();
        p.app.sync_state();
        let line = |k: Option<ViewKind>| match k {
            Some(ViewKind::Spectrum(l)) => (l.len(), l[0], l[799]),
            other => panic!("a line: {other:?}"),
        };
        assert_eq!(line(kind(&mut p, 0)), (800, 255, 255), "pass {pass}: VRX1's, at the top of its scale");
        assert_eq!(line(kind(&mut p, 1)), (800, 0, 0), "pass {pass}: VRX2's, at the bottom of its own");
        // A row more for VRX1 only.
        p.app.surface_config.set_view(None, "P1", "key0", sdr_remote_surface::mapping::View::Waterfall);
        p.app.surface_config.set_view(None, "P1", "key1", sdr_remote_surface::mapping::View::Waterfall);
        let (one, two) = (rows(&mut p, 0), rows(&mut p, 1));
        for sequence in [2, 3] {
            there.vrx1_extracted_sequence = sequence;
            tx.send(there.clone()).unwrap();
            p.app.sync_state();
            rows(&mut p, 0);
        }
        assert_eq!((rows(&mut p, 0), rows(&mut p, 1)), (one + 1, two), "pass {pass}: two spectra, a row in VRX1's waterfall only");
        // A new session: the server's old ones forgotten, as the engine does, and none fresh.
        there.forget_spectra();
        there.session_generation += 1;
        there.session_started_at = Some(Instant::now());
        tx.send(there.clone()).unwrap();
        p.app.sync_state();
        assert!(p.app.vrx1_spectrum.age().is_none() && p.app.vrx2_spectrum.age().is_none(), "pass {pass}: neither has one");
        assert_eq!((rows(&mut p, 0), rows(&mut p, 1)), (0, 0), "pass {pass}: both waterfalls empty");
    }
}

/// A strip whose file says the curved scale (written by hand: a tap never chooses it there) shows
/// the bar, and a tap goes on to the spectrum. Twice.
#[test]
fn a_strip_shows_the_bar_for_the_curved_scale() {
    use sdr_remote_surface::mapping::View;
    use sdr_remote_surface::n4pro::STRIP_SCREEN;
    use sdr_remote_surface::screen::{MeterView, Strip, ViewKind};
    let file = settings_file();
    for pass in 0..2 {
        let mut p = Panel::new(&file, "n4pro:N4:strip0:rx1_meter\nview:N4:strip0:analog\n");
        p.app.surface_modules.push(("N4".into(), Module::N4Pro, true));
        p.frame();
        let kind = |p: &mut Panel| match p.screen("N4", STRIP_SCREEN).strip {
            Some(Strip::View { view: MeterView { kind, .. }, .. }) => kind,
            other => panic!("{other:?}"),
        };
        assert!(matches!(kind(&mut p), ViewKind::Meter(_)), "pass {pass}: the bar");
        p.press("N4", "strip0");
        assert_eq!(p.app.surface_config.view_of("N4", "strip0", None), Some(View::Spectrum), "pass {pass}");
        assert!(matches!(kind(&mut p), ViewKind::Spectrum(_)), "pass {pass}: the spectrum");
    }
}

/// Two meters on one strip, RX1's on strip0 in sight and RX2's on strip1 under it: a tap on strip1
/// moves the meter in sight, not the one that is not. With RX2 gone the same. Twice.
#[test]
fn a_tap_on_the_strip_moves_the_meter_in_sight() {
    let file = settings_file();
    let mut p = Panel::new(&file, "n4pro:N4:strip0:rx1_meter\nn4pro:N4:strip1:rx2_meter\nview:N4:strip0:spectrum\nview:N4:strip1:spectrum\n");
    p.app.surface_modules.push(("N4".into(), Module::N4Pro, true));
    let views = |p: &Panel| ["strip0", "strip1"].map(|z| p.app.surface_config.view_of("N4", z, None));
    use sdr_remote_surface::mapping::View;
    for pass in 0..2 {
        for present in [true, false] {
            p.app.rx2_present = present;
            p.frame();
            let [rx1, rx2] = views(&p);
            p.press("N4", "strip1");
            assert_eq!(views(&p), [rx1.map(|v| v.next(true, true, false)).or(Some(View::Spectrum)), rx2], "pass {pass}, RX2 there {present}");
        }
        p.app.rx2_present = true;
    }
}

/// A group's member that works now on a zone of the strip shows there and takes its tap; the strip
/// is no meter while it does, the zone that carries the meter shows no meter of its own and asks for
/// no spectrum, and a tap on it changes nothing. A member whose knob is gone works not: the strip is
/// the meter again, and is not once the knob is back. Once the group is off the meter is back.
/// Twice.
#[test]
fn a_member_on_the_strip_goes_before_its_meter() {
    use sdr_remote_surface::n4pro::STRIP_SCREEN;
    let file = settings_file();
    let mut p = Panel::new(&file, "group:Vol:P1:key1\nmember:Vol:K1:knob0:N4:strip0:rx1_volume\nn4pro:N4:strip1:rx1_meter\nview:N4:strip1:spectrum\n");
    p.app.surface_modules.push(("N4".into(), Module::N4Pro, true));
    let view = |p: &Panel| p.app.surface_config.view_of("N4", "strip1", None);
    let is_meter = |p: &mut Panel| matches!(p.screen("N4", STRIP_SCREEN).strip, Some(Strip::View { .. }));
    for pass in 0..2 {
        assert!(is_meter(&mut p) && p.app.rx1_spectrum_wanted(), "pass {pass}: the meter, with its spectrum");
        p.press("P1", "key1");
        assert!(p.app.surface_groups_on.is_on("Vol"), "pass {pass}");
        assert_eq!(p.screen("N4", STRIP_SCREEN), ScreenContent::blank(), "pass {pass}: no meter while the member is there");
        let member = p.screen("N4", 10);
        assert!(member.strip != Some(Strip::Clear) && !member.title.is_empty(), "pass {pass}: the member's zone in sight {member:?}");
        assert!(p.screen("N4", 11).meter.is_none(), "pass {pass}: no meter of the zone's own");
        assert!(!p.app.rx1_spectrum_wanted(), "pass {pass}: and no spectrum asked for");
        let before = view(&p);
        p.press("N4", "strip0");
        p.press("N4", "strip1");
        assert_eq!(view(&p), before, "pass {pass}: no tap is the meter's");
        // The knob that turns the member goes, and comes back.
        let knob = p.app.surface_modules.iter().position(|m| m.0 == "K1").unwrap();
        let k1 = p.app.surface_modules.remove(knob);
        p.frame();
        assert!(is_meter(&mut p) && p.app.rx1_spectrum_wanted(), "pass {pass}: without its knob the member takes nothing");
        p.app.surface_modules.push(k1);
        p.frame();
        assert_eq!(p.screen("N4", STRIP_SCREEN), ScreenContent::blank(), "pass {pass}: with it back the member again");
        p.press("P1", "key1");
        assert!(is_meter(&mut p), "pass {pass}: the meter back");
    }
}

/// A knob shown on a key whose meter is not there (no RX2): the key says so until the knob turns,
/// then shows the knob's value, as any key that shows nothing; with RX2 there the meter stays in
/// sight. Twice.
#[test]
fn a_meter_that_is_not_there_lets_a_knob_show() {
    let file = settings_file();
    let mut p = Panel::new(&file, "masterhub:K1:knob0:rx1_volume\ndisplay:K1:knob0:P1:key0\nmasterhub:P1:key0:rx2_meter\n");
    for pass in 0..2 {
        p.app.rx2_present = false;
        p.turn("knob0", 1);
        let key = p.screen("P1", 0);
        assert!(key.meter.is_none() && key.title != p.app.not_available_text(), "pass {pass}: the knob's value {key:?}");
        p.app.rx2_present = true;
        p.turn("knob0", -1);
        assert!(p.screen("P1", 0).meter.is_some(), "pass {pass}: the meter in sight");
    }
}

/// RX1's and RX2's passbands on their meters, through the server state as it comes, with both
/// windows never drawn: round each receiver's own frequency and filter, and following a retune of
/// each. Twice.
#[test]
fn each_meter_has_its_receivers_passband_without_its_window() {
    use sdr_remote_logic::state::RadioState;
    let file = settings_file();
    let mut p = Panel::new(&file, "masterhub:P1:key0:rx1_meter\nview:P1:key0:spectrum\nmasterhub:P1:key1:rx2_meter\nview:P1:key1:spectrum\n");
    let (tx, rx) = tokio::sync::watch::channel(RadioState::default());
    p.app.state_rx = rx;
    let mut there = RadioState::default();
    there.connected = true;
    (there.filter_low_hz, there.filter_high_hz, there.filter_rx2_low_hz, there.filter_rx2_high_hz) = (100, 2_800, 200, 2_400);
    (there.spectrum_bins, there.spectrum_center_hz, there.spectrum_span_hz) = (vec![1; 800], 14_200_000, 48_000);
    (there.rx2_spectrum_bins, there.rx2_spectrum_center_hz, there.rx2_spectrum_span_hz) = (vec![1; 800], 7_100_000, 48_000);
    let band = |p: &mut Panel, key: u8| p.screen("P1", key).meter.and_then(|m| m.band).expect("a passband");
    let near = |(lo, hi): (f32, f32), (a, b): (f64, f64)| (f64::from(lo) - a).abs() < 1e-4 && (f64::from(hi) - b).abs() < 1e-4;
    for pass in 0..2 {
        live(&mut p.app);
        (p.app.spectrum_enabled, p.app.rx2_spectrum_enabled, p.app.smooth_vfo_hz, p.app.rx2_smooth_vfo_hz) = (false, false, 0.0, 0.0);
        for (step, shift) in [(1u16, 0u64), (2, 12_000)] {
            (there.frequency_hz, there.frequency_rx2_hz) = (14_200_000 + shift, 7_100_000 + shift);
            (there.spectrum_sequence, there.rx2_spectrum_sequence) = (step + pass as u16 * 2, step + pass as u16 * 2);
            tx.send(there.clone()).unwrap();
            p.app.sync_state();
            let mid = 0.5 + shift as f64 / 48_000.0;
            let rx1 = band(&mut p, 0);
            assert!(near(rx1, (mid + 100.0 / 48_000.0, mid + 2_800.0 / 48_000.0)), "pass {pass}, {shift} Hz up: RX1 {rx1:?}");
            let rx2 = band(&mut p, 1);
            assert!(near(rx2, (mid + 200.0 / 48_000.0, mid + 2_400.0 / 48_000.0)), "pass {pass}, {shift} Hz up: RX2 {rx2:?}");
        }
    }
}

/// A radio's own window is read for the PTT only when it is drawn, through the frame `update` runs
/// (`ui_frame`): after a screen without the PTT every PTT stays off while the space bar is down in
/// such a window, and only then. Open and its radio there, the space bar held in it is read; open with
/// its radio gone, or closed with it there, it is neither drawn nor read, and egui makes no empty
/// window of it that a pop-out drawn after (a VRX's) shows. Each radio, the other closed with its
/// radio there, two frames on one context, twice.
#[test]
fn a_radio_window_is_read_only_when_drawn() {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};
    let seen: Arc<Mutex<Vec<(egui::ViewportId, Option<String>)>>> = Arc::default();
    let into = seen.clone();
    let closing = Arc::new(AtomicBool::new(false));
    let close = closing.clone();
    // Every window of its own has the space bar down, and its close button pressed while `closing`;
    // the main window has nothing.
    egui::Context::set_immediate_viewport_renderer(move |ctx, mut vp| {
        let own = egui::ViewportInfo { events: if close.load(Ordering::Relaxed) { vec![egui::ViewportEvent::Close] } else { vec![] }, ..Default::default() };
        let viewports = [(egui::ViewportId::ROOT, Default::default()), (vp.ids.this, own)].into_iter().collect();
        let events = vec![egui::Event::Key { key: egui::Key::Space, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() }];
        let out = ctx.run(egui::RawInput { viewport_id: vp.ids.this, viewports, events, ..Default::default() }, |ctx| (vp.viewport_ui_cb)(ctx));
        into.lock().unwrap().extend(out.viewport_output.iter().map(|(id, v)| (*id, v.builder.title.clone())));
    });
    let file = settings_file();
    let mut p = Panel::new(&file, "");
    let vrx = egui::ViewportId::from_hash_of("vrx1_popout");
    // One context for every frame, as the client has.
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    for pass in 0..2 {
        for slot in [0usize, 1] {
            let own = egui::ViewportId::from_hash_of(if slot == 0 { "yaesu_popout" } else { "yaesu2_popout" });
            // Absent before it ever keyed: a radio's window that keys stays while its radio goes
            // (`usb_lost_showing`); closed after it did, which lets go: with its close button, and
            // shut by a control.
            for (open, there, shut) in [(true, false, false), (true, true, false), (true, true, true), (false, true, false)] {
                closing.store(shut, Ordering::Relaxed);
                for frame in 0..2 {
                    // This radio as the case says; the other closed with its radio there.
                    (p.app.yaesu_popout, p.app.yaesu2_popout) = if slot == 0 { (open, false) } else { (false, open) };
                    (p.app.yaesu_present_last, p.app.yaesu2_present_last) = if slot == 0 { (there, true) } else { (true, there) };
                    seen.lock().unwrap().clear();
                    // A screen without the PTT was there, and everything has been up since long
                    // enough: what is down in this frame alone keeps the PTT off.
                    let long_ago = Instant::now().checked_sub(Duration::from_secs(60)).unwrap();
                    p.app.ptt_kept_off.keeps_off(true, false, long_ago);
                    p.app.ptt_kept_off.keeps_off(false, false, long_ago);
                    let viewports = [egui::ViewportId::ROOT, own, vrx].into_iter().map(|id| (id, Default::default())).collect();
                    let _ = ctx.run(egui::RawInput { viewports, ..Default::default() }, |ctx| {
                        p.app.ui_frame(ctx);
                        ctx.show_viewport_immediate(vrx, egui::ViewportBuilder::default().with_title("VRX1"), |_, _| {});
                    });
                    let case = format!("pass {pass}, slot {slot}, open {open}, there {there}, close button {shut}, frame {frame}");
                    assert_eq!(p.app.ptt_kept_off.on(), open && there && !shut, "{case}: read");
                    assert_eq!(if slot == 0 { p.app.yaesu_popout } else { p.app.yaesu2_popout }, open && !shut, "{case}: open after");
                    let made: Vec<_> = seen.lock().unwrap().iter().filter(|(id, title)| title.is_none() && *id != egui::ViewportId::ROOT).cloned().collect();
                    assert_eq!(made, Vec::new(), "{case}: no empty window");
                }
            }
            closing.store(false, Ordering::Relaxed);
        }
    }
}

/// The dial's press shows RX1's spectrum with RX1's window closed: the dial asks for the spectrum,
/// and while it learns, and while the note of what it learned shows, it draws no meter and lets the
/// spectrum go, once; after it asks again, once. Twice.
#[test]
fn a_dial_with_a_note_asks_for_no_spectrum() {
    let file = settings_file();
    let mut p = Panel::new(&file, "masterhub:D1:dialpress:rx1_meter\nview:D1:dialpress:spectrum\n");
    let asked = |p: &mut Panel| -> Vec<String> { p.sent().into_iter().filter(|c| c.starts_with("EnableSpectrum")).collect() };
    p.app.spectrum_enabled = false;
    p.frame();
    asked(&mut p);
    for pass in 0..2 {
        assert!(p.app.rx1_spectrum_wanted(), "pass {pass}: the dial's meter asks");
        // While learning, and the note after it, each its own frames.
        for note in ["learning", "learned"] {
            if note == "learning" {
                p.app.surface_dial_learn = Some(("D1".into(), std::time::Instant::now()));
            } else {
                p.app.surface_dial_note = Some(("D1".into(), Some(RadioFunction::VfoAVolume), std::time::Instant::now()));
            }
            p.frame();
            assert!(p.screen("D1", 0).meter.is_none(), "pass {pass}, {note}: no meter");
            assert!(!p.app.rx1_spectrum_wanted(), "pass {pass}, {note}: and no spectrum asked for");
            assert_eq!(asked(&mut p), ["EnableSpectrum(false)"], "pass {pass}, {note}: the spectrum let go, once");
            p.frame();
            assert_eq!(asked(&mut p), Vec::<String>::new(), "pass {pass}, {note}: not again");
            (p.app.surface_dial_learn, p.app.surface_dial_note) = (None, None);
            p.frame();
            assert!(p.screen("D1", 0).meter.is_some() && p.app.rx1_spectrum_wanted(), "pass {pass}, {note}: after it the meter asks again");
            assert_eq!(asked(&mut p), ["EnableSpectrum(true)"], "pass {pass}, {note}: once");
        }
    }
}

/// A queued arrangement of RX2 carried out while RX1 and RX2 share one window: RX2 has no window of
/// its own, so nothing is told to it (egui would make an empty window of it that a pop-out drawn
/// after shows); it is kept for its own window. RX2 in a window of its own is moved, from inside it
/// as it is drawn. From apart to joined and back on one context, with the frame as `update` starts
/// it: a move waits a frame for its window, no longer. Twice.
#[test]
fn a_queued_arrangement_moves_only_a_window_drawn() {
    use super::arranger::SnapWindow;
    use super::popouts::PopoutKind;
    use std::sync::{Arc, Mutex};
    type Seen = Vec<(egui::ViewportId, Option<String>, Vec<egui::ViewportCommand>)>;
    let seen: Arc<Mutex<Seen>> = Arc::default();
    let into = seen.clone();
    egui::Context::set_immediate_viewport_renderer(move |ctx, mut vp| {
        let viewports = [egui::ViewportId::ROOT, vp.ids.this].into_iter().map(|id| (id, Default::default())).collect();
        let out = ctx.run(egui::RawInput { viewport_id: vp.ids.this, viewports, ..Default::default() }, |ctx| (vp.viewport_ui_cb)(ctx));
        into.lock().unwrap().extend(out.viewport_output.iter().map(|(id, v)| (*id, v.builder.title.clone(), v.commands.clone())));
    });
    let file = settings_file();
    let mut p = Panel::new(&file, "");
    p.app.rx2_present = true;
    let (rx1, rx2, vrx) = ["spectrum_popout", "rx2_popout", "vrx1_popout"].map(egui::ViewportId::from_hash_of).into();
    let (pos, size) = (egui::pos2(100.0, 200.0), egui::vec2(300.0, 400.0));
    let moved = [egui::ViewportCommand::OuterPosition(pos), egui::ViewportCommand::InnerSize(size)];
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    for pass in 0..2 {
        for joined in [false, true, false] {
            p.app.popout_joined = joined;
            p.app.rx2_popout = true;
            // A frame in this state, then the arrangement, then two frames more.
            for frame in 0..4 {
                if frame == 1 {
                    p.app.layout_pending = vec![(SnapWindow::Rx2, pos, size)];
                }
                seen.lock().unwrap().clear();
                let viewports = [egui::ViewportId::ROOT, rx1, rx2, vrx].into_iter().map(|id| (id, Default::default())).collect();
                let out = ctx.run(egui::RawInput { viewports, ..Default::default() }, |ctx| {
                    p.app.begin_popout_frame();
                    p.app.apply_pending_layout();
                    if frame == 1 {
                        // Kept for its window (the joined one has its own place), which the builder takes.
                        assert!(p.app.layout_pending.is_empty() && p.app.rx2_popout_pos == Some(pos) && p.app.rx2_popout_size == Some(size));
                        assert!(!p.app.rx2_popout_init_applied);
                    }
                    let kind = if joined { PopoutKind::Joined } else { PopoutKind::Rx2 };
                    p.app.show_popout(ctx, kind, |_, _| {}, |_| {});
                    ctx.show_viewport_immediate(vrx, egui::ViewportBuilder::default().with_title("VRX1"), |_, _| {});
                });
                let case = format!("pass {pass}, joined {joined}, frame {frame}");
                let seen = seen.lock().unwrap();
                let made: Vec<_> = seen.iter().filter(|(id, title, _)| title.is_none() && *id != egui::ViewportId::ROOT).map(|(id, _, _)| *id).collect();
                assert_eq!(made, Vec::new(), "{case}: no empty window");
                // The main window's pass hands out the commands of all (egui), told inside a window or not.
                // A window opened (again) is raised too; only a move counts here.
                let moves = |c: &[egui::ViewportCommand]| c.iter().filter(|c| matches!(c, egui::ViewportCommand::OuterPosition(_) | egui::ViewportCommand::InnerSize(_))).cloned().collect::<Vec<_>>();
                let told: Vec<_> = out.viewport_output.iter().map(|(id, v)| (*id, moves(&v.commands))).filter(|(_, c)| !c.is_empty()).collect();
                let expect = if frame == 1 && !joined { vec![(rx2, moved.to_vec())] } else { Vec::new() };
                assert_eq!(told, expect, "{case}: told only to RX2's own window, once");
                // Taken by its window as it is drawn, else waiting one frame more and no longer.
                assert_eq!(p.app.popout_moves.is_empty(), frame == 0 || frame == 3 || !joined, "{case}: what waits");
            }
        }
    }
}

/// A meter and a group's member on one zone of the strip: with the member's knob here the member
/// shows and takes the taps; with its knob gone (the module goes, as the bus says) the meter is drawn
/// and a tap on it, or on another zone, goes to its next view; with the knob back the member again.
/// Twice.
#[test]
fn a_meter_drawn_takes_its_tap_over_a_member_without_its_knob() {
    use sdr_remote_surface::n4pro::STRIP_SCREEN;
    let file = settings_file();
    let mut p = Panel::new(&file, "group:Vol:P1:key1\nmember:Vol:K1:knob0:N4:strip0:rx1_volume\nn4pro:N4:strip0:rx1_meter\n");
    p.app.surface_modules.push(("N4".into(), Module::N4Pro, true));
    p.press("P1", "key1");
    let view = |p: &Panel| p.app.surface_config.view_of("N4", "strip0", None);
    for pass in 0..2 {
        assert!(p.app.surface_groups_on.is_on("Vol"), "pass {pass}");
        assert_eq!(p.screen("N4", STRIP_SCREEN), ScreenContent::blank(), "pass {pass}: the member, no meter");
        let before = view(&p);
        p.press("N4", "strip0");
        p.press("N4", "strip2");
        assert_eq!(view(&p), before, "pass {pass}: the member takes the taps");
        p.events.send(SurfaceEvent::Gone { serial: "K1".into() }).unwrap();
        p.frame();
        assert!(matches!(p.screen("N4", STRIP_SCREEN).strip, Some(Strip::View { .. })), "pass {pass}: without its knob the meter");
        p.press("N4", "strip0");
        let first = view(&p);
        assert_ne!(first, before, "pass {pass}: a tap on its zone goes to its next view");
        p.press("N4", "strip2");
        assert_ne!(view(&p), first, "pass {pass}: and a tap on another zone");
        p.events.send(SurfaceEvent::Appeared { serial: "K1".into(), module: Module::Knob, software_ok: true }).unwrap();
        p.frame();
        assert_eq!(p.screen("N4", STRIP_SCREEN), ScreenContent::blank(), "pass {pass}: with its knob back the member");
        let back = view(&p);
        p.press("N4", "strip0");
        assert_eq!(view(&p), back, "pass {pass}: which takes the taps again");
    }
}

/// A meter on a key that a group's member shows on: the member while its knob is here, the meter
/// drawn and taking its press while it is not. Twice.
#[test]
fn a_meter_on_a_key_comes_back_when_the_members_knob_goes() {
    let file = settings_file();
    let mut p = Panel::new(&file, "group:Vol:P1:key1\nmember:Vol:K1:knob0:P1:key0:rx1_volume\nmasterhub:P1:key0:rx1_meter\n");
    p.press("P1", "key1");
    let view = |p: &Panel| p.app.surface_config.view_of("P1", "key0", None);
    for pass in 0..2 {
        assert!(p.screen("P1", 0).meter.is_none(), "pass {pass}: the member");
        let before = view(&p);
        p.press("P1", "key0");
        assert_eq!(view(&p), before, "pass {pass}: which takes the press");
        p.events.send(SurfaceEvent::Gone { serial: "K1".into() }).unwrap();
        p.frame();
        assert!(p.screen("P1", 0).meter.is_some(), "pass {pass}: the meter without the knob");
        p.press("P1", "key0");
        assert_ne!(view(&p), before, "pass {pass}: and its press");
        p.events.send(SurfaceEvent::Appeared { serial: "K1".into(), module: Module::Knob, software_ok: true }).unwrap();
        p.frame();
        assert!(p.screen("P1", 0).meter.is_none(), "pass {pass}: the member again");
    }
}

/// A press on the dial while it shows a note (of learning, or what it learned) moves no view: the
/// note is drawn, not the meter. After the note the press does. Twice.
#[test]
fn a_press_on_a_dial_with_a_note_moves_no_view() {
    let file = settings_file();
    let mut p = Panel::new(&file, "masterhub:D1:dialpress:rx1_meter\n");
    let view = |p: &Panel| p.app.surface_config.view_of("D1", "dialpress", None);
    for pass in 0..2 {
        p.app.surface_dial_note = Some(("D1".into(), Some(RadioFunction::VfoAVolume), std::time::Instant::now()));
        let before = view(&p);
        p.press("D1", "dialpress");
        assert_eq!(view(&p), before, "pass {pass}: the note");
        p.app.surface_dial_note = None;
        p.press("D1", "dialpress");
        assert_ne!(view(&p), before, "pass {pass}: the meter after it");
    }
}


/// An Ultrabeam frequency shown on a key whose meter is not there (no RX2), and RX2 comes before
/// the key is pressed: the press confirms the frequency the key showed, once, and moves no view; once
/// the key shows the meter a press moves its view and sends nothing. Twice.
#[test]
fn a_frequency_still_shown_is_confirmed_over_a_meter_that_came() {
    let file = settings_file();
    let mut p = Panel::new(&file, "masterhub:K1:knob0:ultrabeam_step\ndisplay:K1:knob0:P1:key0\nmasterhub:P1:key0:rx2_meter\n");
    // What a press does in the frame of a change, before the panels show it.
    p.shows_first = false;
    let view = |p: &Panel| p.app.surface_config.view_of("P1", "key0", None);
    let antenna = |p: &mut Panel| -> Vec<String> { p.sent().into_iter().filter(|c| c.starts_with("Ub")).collect() };
    for pass in 0..2 {
        p.app.rx2_present = false;
        p.app.ub_frequency_khz = 14_200;
        p.turn("knob0", 2);
        assert_eq!(p.screen("P1", 0).value, "14250 kHz", "pass {pass}: the choice on the key");
        p.sent();
        let before = view(&p);
        // RX2 is there before the press, the key not drawn again yet.
        p.app.rx2_present = true;
        p.press("P1", "key0");
        assert_eq!(antenna(&mut p), ["UbSetFrequency(14250, 1)"], "pass {pass}: the frequency it showed");
        assert_eq!(view(&p), before, "pass {pass}: and no view");
        assert!(p.screen("P1", 0).meter.is_some(), "pass {pass}: then the meter");
        p.press("P1", "key0");
        assert_eq!(antenna(&mut p), Vec::<String>::new(), "pass {pass}: which sends the antenna nothing");
        assert_ne!(view(&p), before, "pass {pass}: and goes to its next view");
    }
}

/// An arrangement recalled after the windows are drawn (the arranger's window comes last): RX2's
/// own window, open, is moved in the next frame, once, to the last place asked for it there, in
/// egui's points at a zoom that is not 1; the frame after that it is told nothing. RX2 is drawn
/// alone while RX1 is closed, also with joined chosen. Twice.
#[test]
fn a_recalled_arrangement_moves_a_window_in_the_next_frame() {
    use super::arranger::SnapWindow;
    use super::popouts::PopoutKind;
    egui::Context::set_immediate_viewport_renderer(|ctx, mut vp| {
        let viewports = [egui::ViewportId::ROOT, vp.ids.this].into_iter().map(|id| (id, Default::default())).collect();
        let _ = ctx.run(egui::RawInput { viewport_id: vp.ids.this, viewports, ..Default::default() }, |ctx| (vp.viewport_ui_cb)(ctx));
    });
    let file = settings_file();
    let mut p = Panel::new(&file, "");
    p.app.rx2_present = true;
    let rx2 = egui::ViewportId::from_hash_of("rx2_popout");
    let first = (egui::pos2(100.0, 200.0), egui::vec2(300.0, 400.0));
    let last = (egui::pos2(120.0, 240.0), egui::vec2(320.0, 440.0));
    p.app.layout_memories = [first, last].map(|(pos, size)| super::LayoutMemory { name: String::new(), windows: vec![(SnapWindow::Rx2, pos, size)] }).to_vec();
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    ctx.set_zoom_factor(2.0);
    let moves = |out: &egui::FullOutput| -> Vec<(egui::ViewportId, Vec<egui::ViewportCommand>)> {
        out.viewport_output
            .iter()
            .map(|(id, v)| (*id, v.commands.iter().filter(|c| matches!(c, egui::ViewportCommand::OuterPosition(_) | egui::ViewportCommand::InnerSize(_))).cloned().collect::<Vec<_>>()))
            .filter(|(_, c)| !c.is_empty())
            .collect()
    };
    for pass in 0..2 {
        for joined in [false, true] {
            (p.app.popout_joined, p.app.spectrum_popout, p.app.rx2_popout) = (joined, false, true);
            p.app.rx2_spectrum_enabled = true;
            assert!(!p.app.rx_popouts_joined(), "RX2 alone");
            for frame in 0..3 {
                let out = ctx.run(egui::RawInput::default(), |ctx| {
                    p.app.begin_popout_frame();
                    p.app.show_popout(ctx, PopoutKind::Rx2, |_, _| {}, |_| {});
                    if frame == 0 {
                        // Two recalls in one frame, after the windows: the last counts.
                        p.app.recall_layout(ctx, 0);
                        p.app.recall_layout(ctx, 1);
                    }
                });
                let case = format!("pass {pass}, joined chosen {joined}, frame {frame}");
                let z = ctx.zoom_factor();
                assert_eq!(z, 2.0, "{case}");
                let expect = if frame == 1 {
                    vec![(rx2, vec![egui::ViewportCommand::OuterPosition(last.0 / z), egui::ViewportCommand::InnerSize(last.1 / z)])]
                } else {
                    Vec::new()
                };
                assert_eq!(moves(&out), expect, "{case}: moved once, the next frame");
            }
        }
    }
}

/// An Ultrabeam frequency shown on a zone of the strip while RX2's meter on another zone is not
/// there, and RX2 comes before the tap: the tap on that zone confirms the frequency it showed, once,
/// and moves no view; once the strip shows the meter a tap on that zone is the meter's and sends the
/// antenna nothing. Twice.
#[test]
fn a_frequency_still_shown_on_the_strip_is_confirmed_over_a_meter_that_came() {
    use sdr_remote_surface::n4pro::STRIP_SCREEN;
    let file = settings_file();
    let mut p = Panel::new(&file, "n4pro:N4:knob2:ultrabeam_step\ndisplay:N4:knob2:N4:strip2\nn4pro:N4:strip1:rx2_meter\n");
    // What a press does in the frame of a change, before the panels show it.
    p.shows_first = false;
    p.app.surface_modules.push(("N4".into(), Module::N4Pro, true));
    let view = |p: &Panel| p.app.surface_config.view_of("N4", "strip1", None);
    let antenna = |p: &mut Panel| -> Vec<String> { p.sent().into_iter().filter(|c| c.starts_with("Ub")).collect() };
    for pass in 0..2 {
        p.app.rx2_present = false;
        p.app.ub_frequency_khz = 14_200;
        p.input("N4", "knob2", InputValue::Relative(2));
        p.frame();
        assert!(p.app.surface_memory.ub_shown.contains_key(&("N4".to_string(), "strip2".to_string())), "pass {pass}: the choice on its zone");
        antenna(&mut p);
        let before = view(&p);
        // RX2 is there before the tap, the strip not drawn again yet.
        p.app.rx2_present = true;
        p.press("N4", "strip2");
        assert_eq!(antenna(&mut p), ["UbSetFrequency(14250, 1)"], "pass {pass}: the frequency it showed");
        assert_eq!(view(&p), before, "pass {pass}: and no view");
        assert!(matches!(p.screen("N4", STRIP_SCREEN).strip, Some(Strip::View { .. })), "pass {pass}: then the meter");
        p.press("N4", "strip2");
        assert_eq!(antenna(&mut p), Vec::<String>::new(), "pass {pass}: the tap is the meter's");
        assert_ne!(view(&p), before, "pass {pass}: which goes to its next view");
    }
}

/// RX1 and RX2 both there, in the frame `update` runs: apart each is drawn in its own window, joined
/// both in one; a queued arrangement of RX2 moves its own window when apart and nothing when joined,
/// and no window is made empty. From apart to joined and back on one context. Twice.
#[test]
fn rx1_and_rx2_are_drawn_apart_or_joined_and_moved_only_apart() {
    use super::arranger::SnapWindow;
    use std::sync::{Arc, Mutex};
    let seen: Arc<Mutex<Vec<(egui::ViewportId, Option<String>)>>> = Arc::default();
    let into = seen.clone();
    egui::Context::set_immediate_viewport_renderer(move |ctx, mut vp| {
        let viewports = [egui::ViewportId::ROOT, vp.ids.this].into_iter().map(|id| (id, Default::default())).collect();
        let out = ctx.run(egui::RawInput { viewport_id: vp.ids.this, viewports, ..Default::default() }, |ctx| (vp.viewport_ui_cb)(ctx));
        into.lock().unwrap().extend(out.viewport_output.iter().map(|(id, v)| (*id, v.builder.title.clone())));
    });
    let file = settings_file();
    let mut p = Panel::new(&file, "");
    p.app.rx2_present = true;
    (p.app.spectrum_enabled, p.app.spectrum_popout, p.app.rx2_spectrum_enabled) = (true, true, true);
    let (rx1, rx2) = (egui::ViewportId::from_hash_of("spectrum_popout"), egui::ViewportId::from_hash_of("rx2_popout"));
    let (pos, size) = (egui::pos2(130.0, 230.0), egui::vec2(330.0, 430.0));
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    for pass in 0..2 {
        for joined in [false, true, false] {
            p.app.popout_joined = joined;
            for frame in 0..3 {
                if frame == 1 {
                    p.app.layout_pending = vec![(SnapWindow::Rx2, pos, size)];
                }
                seen.lock().unwrap().clear();
                let out = ctx.run(egui::RawInput::default(), |ctx| p.app.ui_frame(ctx));
                let case = format!("pass {pass}, joined {joined}, frame {frame}");
                let mut drawn = p.app.popouts_drawn.clone();
                drawn.sort_by_key(|id| id.0.value());
                let mut expect = if joined { vec![rx1] } else { vec![rx1, rx2] };
                expect.sort_by_key(|id| id.0.value());
                assert_eq!(drawn, expect, "{case}: drawn");
                let made: Vec<_> = seen.lock().unwrap().iter().filter(|(id, title)| title.is_none() && *id != egui::ViewportId::ROOT).cloned().collect();
                assert_eq!(made, Vec::new(), "{case}: no empty window");
                let told: Vec<_> = out
                    .viewport_output
                    .iter()
                    .map(|(id, v)| (*id, v.commands.iter().filter(|c| matches!(c, egui::ViewportCommand::OuterPosition(_) | egui::ViewportCommand::InnerSize(_))).cloned().collect::<Vec<_>>()))
                    .filter(|(_, c)| !c.is_empty())
                    .collect();
                let z = ctx.zoom_factor();
                let moved = vec![(rx2, vec![egui::ViewportCommand::OuterPosition(pos / z), egui::ViewportCommand::InnerSize(size / z)])];
                assert_eq!(told, if frame == 1 && !joined { moved } else { Vec::new() }, "{case}: moved");
            }
        }
    }
}

/// A swipe over the N4's strip in a layer with a swipe list moves the list by its length (half the
/// strip two places, a short one one), to the left toward its end and to the right back, and no
/// further than either end. Every part of a knob goes with its place: a turn does the function of
/// the place, the zone above shows it as the zone of that place did before, and the ring takes its
/// colour. The list stays where it was over a layer change and back, and starts at its first place
/// again once its module went and came. A layer without a list keeps the swipe as a function's
/// turn, one step however far. Twice on one app.
#[test]
fn a_swipe_moves_the_list_and_every_part_of_a_knob_goes_with_its_place() {
    let file = settings_file();
    let mut text = String::from("option:layered_displays:1\noption:keep_by_choice:1\nlayerkey:N4:key0:L\nlayerkey:N4:key1:M\nready:L:N4\nready:M:N4\n");
    for (n, f) in ["drive", "tx_gain", "nr_level", "vfo_a_volume", "rx2_nr_level", "master_volume"].iter().enumerate() {
        text += &format!("in:L:n4pro:N4:knob{n}:{f}\nin:L:display:N4:knob{n}:N4:strip{n}\n");
    }
    text += "in:L:n4pro:N4:strip0:rx1_meter\nin:M:n4pro:N4:knob0:drive\nin:M:n4pro:N4:swipe:drive\n";
    let mut p = Panel::new(&file, &text);
    p.app.surface_modules.push(("N4".into(), Module::N4Pro, true));
    let panel = p.app.surface_panel("N4");
    let zone = |p: &mut Panel, z: u8| {
        let mut c = p.screen("N4", sdr_remote_surface::n4pro::SCREEN_KEYS + z);
        c.frame = None;
        c
    };
    let ring = |p: &mut Panel, r: usize| {
        p.frame();
        p.app.surface_memory.sent.leds["N4"][r]
    };
    let border = |p: &mut Panel, z: u8| p.screen("N4", sdr_remote_surface::n4pro::SCREEN_KEYS + z).frame;
    let at = |p: &Panel| p.app.surface_memory.swipe.get(&("N4".to_string(), Some("L".to_string()))).copied();
    let drive = |p: &mut Panel| p.sent().iter().rev().find_map(|c| c.strip_prefix("SetControl(DriveLevel, ").map(|v| v.trim_end_matches(')').to_string()));
    for pass in 0..2 {
        p.app.surface_set_layer(&panel, Some("L".into()), "");
        p.frame();
        assert_eq!(p.screen("N4", sdr_remote_surface::n4pro::STRIP_SCREEN), ScreenContent::blank(), "pass {pass}: the list goes before a meter over the strip");
        let shown: Vec<ScreenContent> = (0..4).map(|z| zone(&mut p, z)).collect();
        let rings: Vec<_> = (0..4).map(|r| ring(&mut p, r)).collect();
        let borders: Vec<_> = (0..4).map(|z| border(&mut p, z)).collect();
        assert!(borders.iter().all(Option::is_some), "pass {pass}: every zone in the colour of its place: {borders:?}");
        // Half the strip to the left: two places on.
        p.input("N4", "swipe", InputValue::Relative(-44));
        assert_eq!(at(&p), Some(2), "pass {pass}: two places on");
        assert_eq!((border(&mut p, 0), border(&mut p, 1)), (borders[2], borders[3]), "pass {pass}: the borders go with their places");
        // Places 4 and 5 come in on the last two zones in the colours of places 0 and 1.
        assert_eq!((border(&mut p, 2), border(&mut p, 3)), (borders[0], borders[1]), "pass {pass}: round the four");
        assert_eq!((zone(&mut p, 0), zone(&mut p, 1)), (shown[2].clone(), shown[3].clone()), "pass {pass}: the zones show the places they are at");
        assert_ne!(zone(&mut p, 3), shown[3], "pass {pass}: the last zone shows a place past the knobs");
        assert_eq!((ring(&mut p, 0), ring(&mut p, 1)), (rings[2], rings[3]), "pass {pass}: the rings go with their places");
        p.app.surface_memory.moved.clear();
        p.input("N4", "knob3", InputValue::Relative(1));
        assert!(p.app.surface_memory.moved.contains_key(&("N4".to_string(), "knob5".to_string())), "pass {pass}: the last knob turns the last place: {:?}", p.app.surface_memory.moved);
        // The whole strip on goes no further than the end, a short swipe back one place.
        p.input("N4", "swipe", InputValue::Relative(-88));
        assert_eq!(at(&p), Some(2), "pass {pass}: at the end it stops");
        p.input("N4", "swipe", InputValue::Relative(12));
        assert_eq!(at(&p), Some(1), "pass {pass}: one back");
        p.input("N4", "swipe", InputValue::Relative(88));
        assert_eq!(at(&p), Some(0), "pass {pass}: at the start it stops");
        assert_eq!((0..4).map(|z| border(&mut p, z)).collect::<Vec<_>>(), borders, "pass {pass}: and back, the borders as they were");
        p.input("N4", "swipe", InputValue::Relative(-44));
        // Another layer and back: where it was.
        p.app.surface_set_layer(&panel, Some("M".into()), "");
        p.frame();
        p.app.surface_set_layer(&panel, Some("L".into()), "");
        p.frame();
        assert_eq!((at(&p), zone(&mut p, 0)), (Some(2), shown[2].clone()), "pass {pass}: kept over a layer change");
        // In M the swipe is the drive's turn: one step, whatever its length.
        p.app.surface_set_layer(&panel, Some("M".into()), "");
        p.frame();
        p.app.drive_level = 50;
        p.input("N4", "knob0", InputValue::Relative(-1));
        let start = drive(&mut p);
        p.input("N4", "knob0", InputValue::Relative(1));
        p.input("N4", "swipe", InputValue::Relative(-88));
        assert!(start.is_some() && drive(&mut p) == start, "pass {pass}: one step back, not 88: {start:?}");
        // The module gone and back: the list at its first place.
        p.events.send(SurfaceEvent::Gone { serial: "N4".into() }).unwrap();
        p.frame();
        p.events.send(SurfaceEvent::Appeared { serial: "N4".into(), module: Module::N4Pro, software_ok: true }).unwrap();
        p.frame();
        assert_eq!(at(&p), None, "pass {pass}: from the start again");
        // While L is set up a knob is itself, and a swipe moves nothing.
        p.app.surface_config.ready.retain(|r| r.layer != "L");
        p.app.surface_set_layer(&panel, Some("L".into()), "");
        p.frame();
        assert!(!p.app.surface_config.is_ready(Some("L"), &|m| m == "N4"), "pass {pass}: being set up");
        p.input("N4", "swipe", InputValue::Relative(-44));
        p.app.surface_memory.moved.clear();
        p.input("N4", "knob0", InputValue::Relative(1));
        assert_eq!(at(&p), None, "pass {pass}: no swipe while set up");
        p.app.surface_config = SurfaceConfig::parse(&text).0;
    }
}

/// Learning a function as a new place puts it on the place after the last of the layer's list, the
/// first past the knobs in a layer without one, with the zone above showing its knob; a key into a
/// layer or the way back is refused on a place, and the file is as it was. Twice.
#[test]
fn a_new_place_is_learned_after_the_last_and_takes_only_a_function() {
    let file = settings_file();
    let text = "option:layered_displays:1\noption:keep_by_choice:1\nlayerkey:N4:key0:L\nin:L:n4pro:N4:knob0:drive\nready:L:N4\ngroup:H:P1:key9\n";
    let mut p = Panel::new(&file, text);
    p.app.surface_modules.push(("N4".into(), Module::N4Pro, true));
    let panel = p.app.surface_panel("N4");
    p.app.surface_shown_panel = panel.clone();
    p.app.surface_set_layer(&panel, Some("L".into()), "");
    for (pass, (f, place)) in [(RadioFunction::TxGain, "knob4"), (RadioFunction::NrLevel, "knob5")].into_iter().enumerate() {
        p.app.surface_learn_action = f;
        p.app.surface_learning = true;
        p.app.surface_learn_new_place = true;
        p.app.surface_window.shown = true;
        p.input("N4", "knob1", InputValue::Relative(1));
        assert_eq!(p.app.surface_config.function_of("n4pro", "N4", place, Some("L")), Some(f), "pass {pass}: on {place}");
        assert_eq!(p.app.surface_config.function_of("n4pro", "N4", "knob1", Some("L")), None, "pass {pass}: not on the knob itself");
        assert!(p.app.surface_config.links("n4pro", Some("L"), &Default::default()).iter().any(|(_, c, _, s)| c == place && *s == place.replacen("knob", "strip", 1)), "pass {pass}: shown above it");
        assert!(!p.app.surface_learn_new_place && !p.app.surface_learning, "pass {pass}: learned");
        // A layer key or the way back on a knob of a layer with a list: refused, and the file as it
        // was; on a key that is no place each goes on. (A group's key and member: the wizard, below.)
        let path = super::surface_screen::surface_file().unwrap();
        let only = rust_i18n::t!("screen_place_functions_only").to_string();
        for (what, control, value) in [("layer key", "knobpress2", InputValue::Press(true)), ("back", "strip3", InputValue::Press(true))] {
            // Not refused: a key of the base's N4.
            let free = ("N4", "key5");
            for ((module, on), refused) in [(("N4", control), true), (free, false)] {
                let before = p.app.surface_config.clone();
                p.app.save_surface_config();
                let saved = std::fs::read(&path).unwrap();
                p.app.surface_learn_note.clear();
                match what {
                    "layer key" => p.app.surface_learning_layer_key = Some(super::surface_screen::LearningKey::Layer("L/X".into())),
                    _ => p.app.surface_learning_back = Some("L".into()),
                }
                p.app.surface_window.shown = true;
                p.input(module, on, value);
                if refused {
                    assert_eq!((&p.app.surface_config, &p.app.surface_learn_note), (&before, &only), "pass {pass}: {what} refused on {on}");
                    assert_eq!(std::fs::read(&path).unwrap(), saved, "pass {pass}: {what}: the file as it was");
                } else {
                    let c = &p.app.surface_config;
                    let taken = match what {
                        "layer key" => c.layer_keys.iter().any(|k| k.module == "N4" && k.control == "key5"),
                        _ => c.back_key("L", &|_| true).is_some_and(|b| b.module == "N4" && b.control == "key5"),
                    };
                    assert!(taken, "pass {pass}: {what} taken on {module} {on}: {:?}", p.app.surface_learn_note);
                    assert_ne!(std::fs::read(&path).unwrap(), saved, "pass {pass}: {what}: in the file");
                }
                p.app.surface_learning_layer_key = None;
                p.app.surface_learning_back = None;
                p.app.surface_cut_ask = None;
                p.app.surface_config = before;
            }
        }
        p.app.save_surface_config();
    }
}

/// The group wizard takes no place of a swipe list: not as the group's key, not as a member's knob
/// and not as its screen, each said, and nothing in the file; a key that is no place goes on, and
/// Done writes it. (In a layer with a list every knob of the N4 Pro is a place; a member taken is
/// `the_group_wizard_makes_changes_and_removes_a_group`.) Twice, in the same window.
#[test]
fn the_group_wizard_takes_no_place_of_a_swipe_list() {
    let file = settings_file();
    let text = "option:layered_displays:1\noption:keep_by_choice:1\nlayerkey:N4:key0:L\nin:L:n4pro:N4:knob0:drive\nready:L:N4\n";
    let mut p = Panel::new(&file, text);
    p.app.surface_modules.push(("N4".into(), Module::N4Pro, true));
    let panel = p.app.surface_panel("N4");
    p.app.surface_shown_panel = panel.clone();
    p.app.surface_set_layer(&panel, Some("L".into()), "");
    p.app.surface_learn_action = RadioFunction::TxGain;
    p.app.surface_learning = true;
    p.app.surface_learn_new_place = true;
    p.app.surface_window.shown = true;
    p.input("N4", "knob1", InputValue::Relative(1));
    assert!(p.app.surface_config.is_list_place("N4", "knob4", Some("L")), "a list with a place");
    let path = super::surface_screen::surface_file().unwrap();
    let only = rust_i18n::t!("screen_place_functions_only").to_string();
    let note = |p: &Panel| p.app.surface_group_wizard.as_ref().map(|w| w.note.clone()).unwrap_or_default();
    let feed = |p: &mut Panel, serial: &str, control: &str, value: InputValue| {
        p.app.surface_window.shown = true;
        p.input(serial, control, value);
    };
    for pass in 0..2 {
        let name = format!("G{pass}");
        p.app.save_surface_config();
        let saved = std::fs::read(&path).unwrap();
        p.app.surface_group_wizard_start(None, false);
        p.app.surface_group_wizard.as_mut().expect("runs").name = name.clone();
        p.app.surface_group_wizard_next();
        // Its key: a place refused, a key of the panel taken.
        feed(&mut p, "N4", "knob4", InputValue::Press(true));
        assert_eq!((note(&p), p.app.surface_group_wizard.as_ref().unwrap().key.clone()), (only.clone(), None), "pass {pass}: a place as its key");
        feed(&mut p, "N4", "key5", InputValue::Press(true));
        assert_eq!(p.app.surface_group_wizard.as_ref().unwrap().key, Some(("N4".into(), "key5".into())), "pass {pass}: a key");
        p.app.surface_group_wizard_next();
        // A member: a place refused as its knob, and as its screen.
        feed(&mut p, "N4", "knob4", InputValue::Relative(1));
        assert_eq!((note(&p), p.app.surface_group_wizard.as_ref().unwrap().knob.clone()), (only.clone(), None), "pass {pass}: a place as its knob");
        // A screen on the list, with a knob chosen as the wizard would have it.
        p.app.surface_group_wizard.as_mut().unwrap().knob = Some(("N4".into(), "knob1".into()));
        p.app.surface_group_wizard.as_mut().unwrap().note.clear();
        feed(&mut p, "N4", "strip1", InputValue::Press(true));
        assert!(note(&p) == only && p.app.surface_group_wizard.as_ref().unwrap().members.is_empty(), "pass {pass}: a place as its screen: {:?}", note(&p));
        p.app.surface_group_wizard.as_mut().unwrap().knob = None;
        assert_eq!(std::fs::read(&path).unwrap(), saved, "pass {pass}: nothing in the file before Done");
        p.app.surface_group_wizard_next();
        p.app.surface_window.shown = true;
        p.app.surface_group_wizard_done();
        let (read, _) = SurfaceConfig::parse(&std::fs::read_to_string(&path).unwrap());
        let g = read.groups.iter().find(|g| g.name == name).expect("written");
        assert!(g.keys.iter().any(|k| (k.module.as_str(), k.control.as_str()) == ("N4", "key5")) && g.members.is_empty(), "pass {pass}: its key, no member");
        // The next pass as the first.
        let mut c = p.app.surface_config.clone();
        c.groups.retain(|g| g.name != name);
        p.app.surface_config = c;
        p.app.save_surface_config();
    }
}

/// The RF2K-S Reset key: red while the amplifier has a fault, and a press then sends the reset
/// the devices tab's red button sends, once on the press and not on the release, also while the
/// fault is still there; dark without one, and a press does nothing; nothing either with a fault
/// while the amplifier is not connected. Twice.
#[test]
fn the_rf2k_reset_key_is_red_on_a_fault_and_only_then_resets() {
    use sdr_remote_logic::panel_look::{KEY_OFF, KEY_TRANSMIT};
    let file = settings_file();
    let mut p = Panel::new(&file, "option:layered_displays:1\noption:keep_by_choice:1\nn4pro:N4:key0:rf2k_error_reset\n");
    p.app.surface_modules.push(("N4".into(), Module::N4Pro, true));
    p.app.rf2k_connected = true;
    for pass in 0..2 {
        p.app.rf2k_error_state = 3;
        assert_eq!(p.screen("N4", sdr_remote_logic::panel_output::screens(Module::N4Pro)[0].0).colour, KEY_TRANSMIT, "pass {pass}: red on a fault");
        p.sent();
        let resets = |p: &mut Panel| p.sent().iter().filter(|c| *c == "Rf2kErrorReset").count();
        p.input("N4", "key0", InputValue::Press(true));
        assert_eq!(resets(&mut p), 1, "pass {pass}: reset sent on the press");
        p.input("N4", "key0", InputValue::Press(false));
        assert_eq!(resets(&mut p), 0, "pass {pass}: not on the release, the fault still there");
        p.app.rf2k_connected = false;
        p.press("N4", "key0");
        assert_eq!(resets(&mut p), 0, "pass {pass}: not while it is not connected");
        p.app.rf2k_connected = true;
        p.app.rf2k_error_state = 0;
        assert_eq!(p.screen("N4", sdr_remote_logic::panel_output::screens(Module::N4Pro)[0].0).colour, KEY_OFF, "pass {pass}: dark without one");
        p.press("N4", "key0");
        assert!(!p.sent().iter().any(|c| c == "Rf2kErrorReset"), "pass {pass}: nothing to reset");
    }
    // The same press the way MIDI gives it, straight to the function without the panel's check of
    // the equipment: a fault kept from before the amplifier went resets nothing.
    for pass in 0..2 {
        for (connected, fault, resets) in [(true, 3, 1), (true, 0, 0), (false, 3, 0), (false, 0, 0)] {
            (p.app.rf2k_connected, p.app.rf2k_error_state) = (connected, fault);
            p.sent();
            p.app.run_press(RadioFunction::Rf2kErrorReset, true);
            p.app.run_press(RadioFunction::Rf2kErrorReset, false);
            assert_eq!(p.sent().iter().filter(|c| *c == "Rf2kErrorReset").count(), resets, "pass {pass}: connected {connected}, fault {fault}");
        }
    }
}

/// A PTT never goes on a place of a swipe list: the N4 says no release of a knob's press or a zone,
/// and a place past the four knobs is one of them, swiped there. Not as a new place, not by
/// learning on a knob the list moved, not from the file; and a press after a swipe keys nothing,
/// where a key that is no place keys the SDR. The press and the zone, hold-to-talk and switched.
#[test]
fn a_ptt_never_goes_on_a_place_of_a_swipe_list() {
    let file = settings_file();
    let text = "option:layered_displays:1\noption:keep_by_choice:1\nlayerkey:N4:key0:L\nin:L:n4pro:N4:knob0:drive\nin:L:n4pro:N4:knob5:tx_gain\nin:L:n4pro:N4:key5:ptt\nready:L:N4\n";
    let (read, unread) = SurfaceConfig::parse(&format!("{text}in:L:n4pro:N4:knobpress5:ptt\nin:L:n4pro:N4:strip4:ptt\n"));
    assert_eq!(unread.len(), 2, "not read from the file: {unread:?}");
    assert_eq!((read.function_of("n4pro", "N4", "knobpress5", Some("L")), read.function_of("n4pro", "N4", "strip4", Some("L"))), (None, None));
    let mut p = Panel::new(&file, text);
    p.app.surface_modules.push(("N4".into(), Module::N4Pro, true));
    let panel = p.app.surface_panel("N4");
    p.app.surface_shown_panel = panel.clone();
    p.app.surface_set_layer(&panel, Some("L".into()), "");
    p.frame();
    let learn = |p: &mut Panel, new_place: bool, control: &str| {
        p.app.surface_learn_action = RadioFunction::Ptt;
        p.app.surface_learning = true;
        p.app.surface_learn_new_place = new_place;
        p.app.surface_window.shown = true;
        p.input("N4", control, InputValue::Press(true));
        p.app.surface_window.shown = true;
        p.input("N4", control, InputValue::Press(false));
        p.app.surface_learning = false;
        p.app.surface_learn_new_place = false;
    };
    // The PTT commands the frame that decides on the PTT sends.
    let ptt = |p: &mut Panel| {
        p.app.drive_ptt();
        p.sent().into_iter().filter(|c| c.starts_with("SetPtt")).collect::<Vec<_>>()
    };
    p.app.thetis_ptt_allowed = true;
    for (pass, toggle) in [false, true].into_iter().enumerate() {
        p.app.surface_config.ptt_toggle = toggle;
        p.input("N4", "key5", InputValue::Press(true));
        assert_eq!(ptt(&mut p), ["SetPtt(true)"], "pass {pass}: a key that is no place keys the SDR");
        p.input("N4", "key5", InputValue::Press(false));
        if toggle {
            p.press("N4", "key5");
        }
        assert_eq!(ptt(&mut p), ["SetPtt(false)"], "pass {pass}: and lets go");
        for control in ["knobpress1", "strip1"] {
            let before = p.app.surface_config.clone();
            learn(&mut p, true, control);
            assert_eq!(p.app.surface_config, before, "pass {pass}: {control} as a new place refused");
            assert_eq!(p.app.surface_learn_note, rust_i18n::t!("screen_ptt_on_a_press_without_release").to_string(), "pass {pass}: {control}");
            // The list at its end: the last knob is the last place, past the four.
            p.input("N4", "swipe", InputValue::Relative(-88));
            learn(&mut p, false, &control.replace('1', "3"));
            assert_eq!(p.app.surface_config, before, "pass {pass}: {control} on a knob at a place past the four refused");
            assert_eq!(p.app.surface_learn_note, rust_i18n::t!("screen_ptt_on_a_press_without_release").to_string(), "pass {pass}: {control} swiped");
            p.app.surface_learn_note.clear();
            p.input("N4", &control.replace('1', "3"), InputValue::Press(true));
            assert!(!p.app.tx_latches(0).0.surface && ptt(&mut p).is_empty(), "pass {pass}: {control}: nothing keyed on the press");
            p.input("N4", &control.replace('1', "3"), InputValue::Press(false));
            assert!(!p.app.tx_latches(0).0.surface && ptt(&mut p).is_empty(), "pass {pass}: {control}: nor on the release");
            p.input("N4", "swipe", InputValue::Relative(88));
        }
    }
}

/// The carousel's knob on the owner's panel (the last knob, off, with the base): while the carousel
/// is off its turn and zone go with the swipe list and its press switches the carousel on; the
/// press of another knob at its place does nothing. While it is on, the knob turns the carousel
/// and the list goes over the other three. Turning it while a layer key is learned puts the layer
/// in the carousel, also in a layer with a list; a key on another knob of the list is refused.
/// Off, on, off on one app, the list swiped each time.
#[test]
fn the_carousel_knob_goes_with_the_list_while_it_is_off_and_turns_the_carousel_while_on() {
    let file = settings_file();
    let text = "option:layered_displays:1\noption:keep_by_choice:1\nlayerkey:N4:key0:L\n\
                in:L:n4pro:N4:knob0:drive\nin:L:n4pro:N4:knob3:tx_gain\nin:L:n4pro:N4:knob4:nr_level\nin:L:n4pro:N4:knobpress4:nr_toggle\n\
                in:L:n4pro:N4:knobpress2:anf_toggle\nin:L:display:N4:knob4:N4:strip4\nready:L:N4\ncarousel:n4pro:N4:knob3:off:L,M:base\nlayerkey:N4:key1:M\nin:M:n4pro:N4:knob0:drive\nready:M:N4\n";
    let mut p = Panel::new(&file, text);
    p.app.surface_modules.push(("N4".into(), Module::N4Pro, true));
    let panel = p.app.surface_panel("N4");
    p.app.surface_shown_panel = panel.clone();
    p.app.surface_set_layer(&panel, Some("L".into()), "");
    p.frame();
    let on = |p: &Panel| p.app.surface_config.carousel_of("N4").is_some_and(|c| c.on);
    let moved = |p: &mut Panel, control: &str| {
        p.app.surface_memory.moved.clear();
        p.input("N4", control, InputValue::Relative(1));
        p.app.surface_memory.moved.keys().map(|(_, c)| c.clone()).collect::<Vec<_>>()
    };
    for pass in 0..2 {
        assert!(!on(&p), "pass {pass}: off");
        p.input("N4", "swipe", InputValue::Relative(-12));
        assert_eq!(moved(&mut p, "knob3"), ["knob4"], "pass {pass}: off, the carousel's knob turns the place it is at");
        assert_eq!(moved(&mut p, "knob2"), ["knob3"], "pass {pass}: and its own place is on the knob before");
        p.sent();
        p.press("N4", "knobpress2");
        assert!(!on(&p), "pass {pass}: a press at the carousel knob's place switches nothing");
        assert_eq!(p.sent(), Vec::<String>::new(), "pass {pass}: nor does what the knob's own place has on its press");
        assert_eq!(p.app.surface_layer_of("N4").as_deref(), Some("L"), "pass {pass}: and leaves the layer");
        // Learning, that press says why it takes nothing, and learning goes on.
        let before = p.app.surface_config.clone();
        p.app.surface_learn_action = RadioFunction::AnfToggle;
        p.app.surface_learning = true;
        p.app.surface_window.shown = true;
        p.input("N4", "knobpress2", InputValue::Press(true));
        assert_eq!(
            (&p.app.surface_config, p.app.surface_learn_note.clone(), p.app.surface_learning),
            (&before, rust_i18n::t!("screen_carousel_press").to_string(), true),
            "pass {pass}: learning, a press at the carousel knob's place"
        );
        p.app.surface_window.shown = true;
        p.input("N4", "knobpress2", InputValue::Press(false));
        p.app.surface_learning = false;
        p.app.surface_learn_note.clear();
        // Dropped there in the drawing: refused as learning refuses it.
        let before = p.app.surface_config.clone();
        assert!(!p.app.surface_drop("N4", "knobpress2", RadioFunction::AnfToggle), "pass {pass}: a drop at the carousel knob's place");
        assert_eq!((&p.app.surface_config, p.app.surface_learn_note.clone()), (&before, rust_i18n::t!("screen_carousel_press").to_string()), "pass {pass}: as learning");
        p.app.surface_learn_note.clear();
        p.press("N4", "knobpress3");
        assert!(on(&p), "pass {pass}: its own press switches it on");
        assert_eq!(p.app.surface_layer_of("N4").as_deref(), Some("L"), "pass {pass}: on the stop of the layer that is on");
        assert_eq!(moved(&mut p, "knob2"), ["knob4"], "pass {pass}: on, the list goes over the other three");
        // A layer key learned by turning the carousel's knob: into the carousel, in a layer with a
        // list. On another knob of the list: refused.
        let before = p.app.surface_config.clone();
        p.app.surface_learning_layer_key = Some(super::surface_screen::LearningKey::Layer("L/X".into()));
        p.app.surface_window.shown = true;
        p.input("N4", "knobpress1", InputValue::Press(true));
        assert_eq!((&p.app.surface_config, p.app.surface_learn_note.clone()), (&before, rust_i18n::t!("screen_place_functions_only").to_string()), "pass {pass}: refused on a place");
        p.app.surface_window.shown = true;
        p.input("N4", "knob3", InputValue::Relative(1));
        assert!(p.app.surface_config.carousel_of("N4").is_some_and(|c| c.layers.iter().any(|l| l == "L/X")), "pass {pass}: into the carousel: {:?}", p.app.surface_learn_note);
        p.app.surface_cut_ask = None;
        p.app.surface_adding_turn = None;
        p.app.surface_learning_layer_key = None;
        p.app.surface_config = before;
        p.app.surface_set_layer(&panel, Some("L".into()), "");
        p.press("N4", "knobpress3");
        assert!(!on(&p), "pass {pass}: off again");
        p.input("N4", "swipe", InputValue::Relative(88));
    }
    // Off and learning a layer key: the turn of the carousel's knob puts it in the carousel too.
    p.app.surface_learning_layer_key = Some(super::surface_screen::LearningKey::Layer("L/Y".into()));
    p.app.surface_window.shown = true;
    p.input("N4", "swipe", InputValue::Relative(-12));
    p.app.surface_window.shown = true;
    p.input("N4", "knob3", InputValue::Relative(1));
    assert!(p.app.surface_config.carousel_of("N4").is_some_and(|c| c.layers.iter().any(|l| l == "L/Y")), "off: into the carousel: {:?}", p.app.surface_learn_note);
}

/// Learning as a new place while every knob of the layer keeps its place is refused, with why, and
/// the place that is there stays as it was, in the file too.
#[test]
fn a_new_place_is_refused_while_no_knob_is_free() {
    let file = settings_file();
    let mut text = String::from("option:layered_displays:1\noption:keep_by_choice:1\nlayerkey:N4:key0:L\nin:L:n4pro:N4:knob4:drive\nin:L:display:N4:knob4:N4:strip4\nready:L:N4\n");
    for n in 0..4 {
        text += &format!("in:L:layerkey:N4:knobpress{n}:L/K{n}\nin:L/K{n}:n4pro:N4:key3:mode_usb\nready:L/K{n}:N4\n");
    }
    let mut p = Panel::new(&file, &text);
    p.app.surface_modules.push(("N4".into(), Module::N4Pro, true));
    let panel = p.app.surface_panel("N4");
    p.app.surface_shown_panel = panel.clone();
    p.app.surface_set_layer(&panel, Some("L".into()), "");
    p.app.save_surface_config();
    let path = super::surface_screen::surface_file().unwrap();
    let saved = std::fs::read(&path).unwrap();
    for pass in 0..2 {
        let before = p.app.surface_config.clone();
        p.app.surface_learn_action = RadioFunction::TxGain;
        p.app.surface_learning = true;
        p.app.surface_learn_new_place = true;
        p.app.surface_window.shown = true;
        p.input("N4", "knob1", InputValue::Relative(1));
        assert_eq!(p.app.surface_config, before, "pass {pass}: nothing learned");
        assert_eq!(p.app.surface_learn_note, rust_i18n::t!("screen_place_no_free_knob").to_string(), "pass {pass}");
        assert_eq!(p.app.surface_config.function_of("n4pro", "N4", "knob4", Some("L")), Some(RadioFunction::Drive), "pass {pass}");
        assert!(p.app.surface_config.links("n4pro", Some("L"), &Default::default()).iter().any(|(_, c, _, s)| c == "knob4" && s == "strip4"), "pass {pass}: and its screen");
        assert_eq!(std::fs::read(&path).unwrap(), saved, "pass {pass}: the file as it was");
        p.app.surface_learning = false;
        p.app.surface_learn_new_place = false;
    }
}

/// A layer change lets a press do only what the module shows: key 3 is USB in the base and the PTT
/// in layer M, key 0 the layer key. Until the module wrote the layer, key 3 keys nothing and sets no
/// mode, also one output short, also with an input read before the last write and handled after
/// it, and also after a new session in between; written, it keys. Key 5 is the PTT in both layers
/// and keys at once. A key that holds the PTT and whose release was lost is let go of by its next
/// press, also while that press waits. Twice on one app.
#[test]
fn a_layer_change_lets_a_press_do_only_what_the_module_shows() {
    let file = settings_file();
    let text = "masterhub:P1:key3:mode_usb\nmasterhub:P1:key5:ptt\nlayerkey:P1:key0:M\nready:M\nin:M:masterhub:P1:key3:ptt\nin:M:masterhub:P1:key5:ptt\n";
    let mut p = Panel::new(&file, text);
    let open = p.app.surface.open_for_test("P1");
    let last = |p: &mut Panel| {
        p.frame();
        open.try_iter().map(|(n, _)| n).max()
    };
    let written = |p: &mut Panel| {
        if let Some(n) = last(p) {
            p.app.surface.set_shown_for_test("P1", n);
        }
    };
    written(&mut p);
    let on = InputValue::Press(true);
    let off = InputValue::Press(false);
    for pass in 0..2 {
        p.press("P1", "key0");
        assert_eq!(p.app.surface_layer_of("P1").as_deref(), Some("M"), "pass {pass}: the layer on");
        let made = last(&mut p).expect("the layer shows");
        p.sent();
        // Not written: key 3 still shows USB.
        p.input("P1", "key3", on);
        assert!(!p.app.thetis_latches.surface, "pass {pass}: no PTT on a key that shows USB");
        p.input("P1", "key3", off);
        assert_eq!(p.sent(), Vec::<String>::new(), "pass {pass}: and no mode");
        // Key 5 is the PTT in both: it keys at once.
        p.input("P1", "key5", on);
        assert!(p.app.thetis_latches.surface, "pass {pass}: the same in both layers");
        p.input("P1", "key5", off);
        assert!(!p.app.thetis_latches.surface, "pass {pass}: and lets go");
        // A new session between the change and its picture holds nothing open.
        p.app.surface_memory.new_session();
        p.app.surface.set_shown_for_test("P1", made - 1);
        p.press("P1", "key3");
        assert!(!p.app.thetis_latches.surface && p.sent().is_empty(), "pass {pass}: one output short");
        // Read before the last write and handled after it: as it was read.
        p.app.surface.set_shown_for_test("P1", made);
        p.events.send(SurfaceEvent::Input { serial: "P1".into(), control: "key3".into(), value: on, shown: made - 1, others: p.app.surface.others("P1") }).unwrap();
        p.frame();
        assert!(!p.app.thetis_latches.surface, "pass {pass}: read before it was written");
        p.input("P1", "key3", off);
        p.sent();
        // Written: key 3 keys.
        p.input("P1", "key3", on);
        assert!(p.app.thetis_latches.surface, "pass {pass}: written, it keys");
        // Its release lost, the base on: its next press lets go, and does not set the mode either
        // while the base is not on the module.
        p.press("P1", "key0");
        assert_eq!(p.app.surface_layer_of("P1"), None, "pass {pass}: the base again");
        assert!(p.app.thetis_latches.surface, "pass {pass}: still held");
        p.sent();
        p.input("P1", "key3", on);
        assert!(!p.app.thetis_latches.surface, "pass {pass}: let go of by its next press");
        p.input("P1", "key3", off);
        assert_eq!(p.sent(), Vec::<String>::new(), "pass {pass}: and no mode before the base shows");
        written(&mut p);
        p.press("P1", "key3");
        assert!(!p.sent().is_empty(), "pass {pass}: the base written, key 3 sets the mode");
        assert!(!p.app.thetis_latches.surface);
        written(&mut p);
        // A module that just came, nothing of it written yet: what is made first counts as shown,
        // so the PTT keys and the layer key goes; key 3 after it waits.
        p.events.send(SurfaceEvent::Appeared { serial: "P1".into(), module: Module::Keypad, software_ok: true }).unwrap();
        p.frame();
        p.input("P1", "key5", on);
        assert!(p.app.thetis_latches.surface, "pass {pass}: a module that just came: the PTT keys");
        p.input("P1", "key5", off);
        p.press("P1", "key0");
        assert_eq!(p.app.surface_layer_of("P1").as_deref(), Some("M"), "pass {pass}: and its layer key goes");
        p.input("P1", "key3", on);
        assert!(!p.app.thetis_latches.surface, "pass {pass}: key 3 waits for the layer");
        p.input("P1", "key3", off);
        written(&mut p);
        p.press("P1", "key0");
        written(&mut p);
        p.sent();
    }
}

/// A press that would stop a PTT never waits for the module (toggle mode). Key 3 is USB in the base
/// and the PTT in layer M, key 5 the PTT in both. Twice on one app:
/// - the PTT on, layer M not written yet: key 3 (shown USB, now the PTT) switches it off at once, and
///   sets no mode; pressed again it starts nothing until M is written;
/// - on with key 3 in M, the base not written yet: key 3 (shown the PTT, now USB) switches it off and
///   sets no mode; pressed again nothing, until the base is written;
/// - M written, then the base made and M again, not written: what the module may show in between
///   counts too, so key 3 starts nothing until it is written;
/// - the layer key and key 3 read in one go, before anything of M was made: key 3 stops the PTT.
#[test]
fn a_press_that_stops_a_ptt_never_waits_for_the_module() {
    let file = settings_file();
    let text = "option:ptt_toggle:1\nmasterhub:P1:key3:mode_usb\nmasterhub:P1:key5:ptt\nlayerkey:P1:key0:M\nready:M\n\
        in:M:masterhub:P1:key3:ptt\nin:M:masterhub:P1:key5:ptt\n";
    let mut p = Panel::new(&file, text);
    let open = p.app.surface.open_for_test("P1");
    let written = |p: &mut Panel| {
        p.frame();
        if let Some(n) = open.try_iter().map(|(n, _)| n).max() {
            p.app.surface.set_shown_for_test("P1", n);
        }
    };
    let mode = |p: &mut Panel| p.sent().into_iter().filter(|c| c.contains("Mode")).count();
    let panel = p.app.surface_panel("P1");
    written(&mut p);
    for pass in 0..2 {
        // The new layer's PTT, not shown yet.
        p.press("P1", "key5");
        assert!(p.app.thetis_latches.surface, "pass {pass}: on");
        p.press("P1", "key0");
        assert_eq!(p.app.surface_layer_of("P1").as_deref(), Some("M"), "pass {pass}: the layer on");
        p.sent();
        p.press("P1", "key3");
        assert!(!p.app.thetis_latches.surface, "pass {pass}: the PTT it is now stops at once");
        assert_eq!(mode(&mut p), 0, "pass {pass}: and no mode");
        p.press("P1", "key3");
        assert!(!p.app.thetis_latches.surface, "pass {pass}: off, it starts nothing before M is shown");
        written(&mut p);
        p.press("P1", "key3");
        assert!(p.app.thetis_latches.surface, "pass {pass}: written, it keys");
        // The PTT the module still shows.
        p.press("P1", "key0");
        assert_eq!(p.app.surface_layer_of("P1"), None, "pass {pass}: back to the base");
        p.sent();
        p.press("P1", "key3");
        assert!(!p.app.thetis_latches.surface, "pass {pass}: the PTT it shows stops");
        assert_eq!(mode(&mut p), 0, "pass {pass}: and sets no mode");
        p.press("P1", "key3");
        assert_eq!(mode(&mut p), 0, "pass {pass}: nor pressed again");
        written(&mut p);
        p.press("P1", "key3");
        assert_eq!(mode(&mut p), 1, "pass {pass}: written, the mode");
        // A layer made in between and not written: it may be partly on the module.
        p.app.surface_set_layer(&panel, Some("M".into()), "");
        written(&mut p);
        p.app.surface_set_layer(&panel, None, "");
        p.frame();
        p.app.surface_set_layer(&panel, Some("M".into()), "");
        p.frame();
        p.sent();
        p.press("P1", "key3");
        assert!(!p.app.thetis_latches.surface, "pass {pass}: what was made in between counts");
        written(&mut p);
        p.press("P1", "key3");
        assert!(p.app.thetis_latches.surface, "pass {pass}: written, it keys");
        p.press("P1", "key3");
        assert!(!p.app.thetis_latches.surface, "pass {pass}: and off");
        p.app.surface_set_layer(&panel, None, "");
        written(&mut p);
        p.sent();
        // The layer key and key 3 read in one go, before anything of M was made.
        p.press("P1", "key5");
        assert!(p.app.thetis_latches.surface, "pass {pass}: on again");
        let shown = p.app.surface.shown("P1");
        for (control, value) in [("key0", true), ("key0", false), ("key3", true), ("key3", false)] {
            let value = InputValue::Press(value);
            p.events.send(SurfaceEvent::Input { serial: "P1".into(), control: control.into(), value, shown, others: p.app.surface.others("P1") }).unwrap();
        }
        p.frame();
        assert_eq!(p.app.surface_layer_of("P1").as_deref(), Some("M"), "pass {pass}: in one go, the layer on");
        assert!(!p.app.thetis_latches.surface, "pass {pass}: and the PTT key 3 is now stops at once");
        assert_eq!(mode(&mut p), 0, "pass {pass}: no mode");
        p.app.surface_set_layer(&panel, None, "");
        written(&mut p);
        p.sent();
    }
}

/// A press that waits for the module only stops, in the toggle mode and in the hold mode: every PTT
/// the module shows on that key and the PTT it is now go off, and nothing goes on. Key 3 is radio 1's
/// PTT in the base and the SDR's in layer M, key 5 the SDR's PTT in both; both transmit (multi TX).
/// Layer M on and not written, key 3 (showing radio 1's PTT, now the SDR's) switches both off, and
/// the commands that go out are those two offs; once M is written a new press starts only the SDR. Then a key that shows an Ultrabeam choice and is
/// now the PTT, the choice gone with the layer change: the PTT stops, no Ultrabeam command, and
/// nothing goes on. With one transmitter on and a new session between, see
/// `a_press_that_waits_stops_the_old_transmitter_and_never_keys_the_new`. Twice on one app per mode.
#[test]
fn a_press_that_waits_stops_every_ptt_it_shows_or_is() {
    const SAYS: [&str; 3] = ["SetPtt", "SetYaesuPtt", "SetYaesu2Ptt"];
    for toggle in [true, false] {
        let file = settings_file();
        let text = format!(
            "option:ptt_toggle:{}\nmasterhub:P1:key3:yaesu_ptt\nmasterhub:P1:key5:ptt\nlayerkey:P1:key0:M\nready:M\n\
             in:M:masterhub:P1:key3:ptt\nin:M:masterhub:P1:key5:ptt\n",
            toggle as u8
        );
        let mut p = Panel::new(&file, &text);
        p.app.thetis_ptt_allowed = true;
        p.app.multi_tx = true;
        p.app.yaesu_present_last = true;
        p.app.save_ptt_config();
        let open = p.app.surface.open_for_test("P1");
        let written = |p: &mut Panel| {
            p.frame();
            if let Some(n) = open.try_iter().map(|(n, _)| n).max() {
                p.app.surface.set_shown_for_test("P1", n);
            }
        };
        let ptt = |p: &mut Panel| -> Vec<String> {
            p.app.drive_ptt();
            p.sent().into_iter().filter(|c| SAYS.iter().any(|s| c.starts_with(&format!("{s}(")))).collect()
        };
        let down = |p: &mut Panel, key: &str| p.input("P1", key, InputValue::Press(true));
        let up = |p: &mut Panel, key: &str| p.input("P1", key, InputValue::Press(false));
        let panel = p.app.surface_panel("P1");
        written(&mut p);
        for pass in 0..2 {
            let at = format!("toggle {toggle}, pass {pass}");
            // Both on: in the toggle mode a press each, in the hold mode both held.
            down(&mut p, "key3");
            down(&mut p, "key5");
            if toggle {
                up(&mut p, "key3");
                up(&mut p, "key5");
            }
            assert_eq!(panel_keys(&p), [true, true, false], "{at}: both on");
            ptt(&mut p);
            p.app.surface_set_layer(&panel, Some("M".into()), "");
            p.frame();
            p.sent();
            // Key 3 shows radio 1's PTT and is now the SDR's.
            if toggle {
                down(&mut p, "key3");
            } else {
                // Its release lost: the next press of it lets go of radio 1 first.
                down(&mut p, "key3");
            }
            assert_eq!(panel_keys(&p), [false, false, false], "{at}: both off");
            let mut out = ptt(&mut p);
            out.sort();
            assert_eq!(out, ["SetPtt(false)", "SetYaesuPtt(false)"], "{at}: two offs and nothing on");
            up(&mut p, "key3");
            up(&mut p, "key5");
            assert_eq!(ptt(&mut p), Vec::<String>::new(), "{at}: and nothing after");
            // Written: a new press starts only the SDR, which key 3 is now.
            written(&mut p);
            down(&mut p, "key3");
            if toggle {
                up(&mut p, "key3");
            }
            assert_eq!(panel_keys(&p), [true, false, false], "{at}: written, only the SDR");
            assert_eq!(ptt(&mut p), ["SetPtt(true)"], "{at}: and only its on goes out");
            if toggle {
                down(&mut p, "key3");
            }
            up(&mut p, "key3");
            assert_eq!(panel_keys(&p), [false; 3], "{at}: off again");
            ptt(&mut p);
            p.app.surface_set_layer(&panel, None, "");
            written(&mut p);
            p.sent();
        }
    }
    // A key that shows an Ultrabeam choice in the base (key 0) and is the PTT in the menu layer.
    for toggle in [true, false] {
        let file = settings_file();
        let text = format!("option:ptt_toggle:{}\n{ULTRABEAM}masterhub:P1:key5:ptt\nin:menu:masterhub:P1:key0:ptt\nin:menu:masterhub:P1:key5:ptt\n", toggle as u8);
        let mut p = Panel::new(&file, &text);
        p.app.thetis_ptt_allowed = true;
        let open = ["P1", "D1"].map(|serial| (serial, p.app.surface.open_for_test(serial)));
        let written = |p: &mut Panel| {
            p.frame();
            for (serial, rx) in &open {
                if let Some(n) = rx.try_iter().map(|(n, _)| n).max() {
                    p.app.surface.set_shown_for_test(serial, n);
                }
            }
        };
        let panel = p.app.surface_panel("P1");
        written(&mut p);
        for pass in 0..2 {
            let at = format!("toggle {toggle}, pass {pass}, Ultrabeam");
            p.app.ub_frequency_khz = 14_200;
            p.input("P1", "key5", InputValue::Press(true));
            if toggle {
                p.input("P1", "key5", InputValue::Press(false));
            }
            assert!(p.app.thetis_latches.surface, "{at}: on");
            p.turn("knob0", 1);
            written(&mut p);
            assert!(p.app.surface_memory.ub_shown.keys().any(|(s, k)| s == "P1" && k == "key0"), "{at}: key 0 shows the choice");
            p.app.surface_set_layer(&panel, Some("menu".into()), "");
            p.frame();
            p.app.drive_ptt();
            p.sent();
            p.input("P1", "key0", InputValue::Press(true));
            assert!(!p.app.thetis_latches.surface, "{at}: the PTT it is now stops");
            p.app.drive_ptt();
            let sent = p.sent();
            assert!(sent.iter().any(|c| c == "SetPtt(false)"), "{at}: an off goes out: {sent:?}");
            assert!(!sent.iter().any(|c| c.starts_with("Ub") || c == "SetPtt(true)"), "{at}: no Ultrabeam, nothing on: {sent:?}");
            p.input("P1", "key0", InputValue::Press(false));
            p.input("P1", "key5", InputValue::Press(false));
            written(&mut p);
            p.app.surface_set_layer(&panel, None, "");
            written(&mut p);
            p.app.ub_chosen = None;
            p.frame();
            p.app.drive_ptt();
            p.sent();
        }
    }
}

/// A press that waits, with only the transmitter the key showed on: that one goes off and the one the
/// key is now never goes on, from radio 1 to the SDR and back; a fresh press once the module wrote the
/// layer keys the new one only. With a new session (a real one, through `sync_state`) between the
/// layer change and the press, the session lets go first (the engine did, nothing is sent) and the
/// press then sends nothing. Toggle
/// and hold mode, twice on one app each.
#[test]
fn a_press_that_waits_stops_the_old_transmitter_and_never_keys_the_new() {
    use sdr_remote_logic::state::RadioState;
    const SAYS: [&str; 3] = ["SetPtt", "SetYaesuPtt", "SetYaesu2Ptt"];
    for toggle in [true, false] {
        for (base, layer, old, new, on) in [("yaesu_ptt", "ptt", 1, 0, "SetPtt(true)"), ("ptt", "yaesu_ptt", 0, 1, "SetYaesuPtt(true)")] {
            let file = settings_file();
            let text = format!("option:ptt_toggle:{}\nmasterhub:P1:key3:{base}\nlayerkey:P1:key0:M\nready:M\nin:M:masterhub:P1:key3:{layer}\n", toggle as u8);
            let mut p = Panel::new(&file, &text);
            let (tx, rx) = tokio::sync::watch::channel(RadioState::default());
            p.app.state_rx = rx;
            let mut there = RadioState::default();
            (there.connected, there.thetis_configured, there.yaesu_connected, there.session_generation) = (true, true, true, 1);
            tx.send(there.clone()).unwrap();
            p.app.sync_state();
            p.app.thetis_ptt_allowed = true;
            p.app.yaesu_present_last = true;
            p.app.save_ptt_config();
            let open = p.app.surface.open_for_test("P1");
            let written = |p: &mut Panel| {
                p.frame();
                if let Some(n) = open.try_iter().map(|(n, _)| n).max() {
                    p.app.surface.set_shown_for_test("P1", n);
                }
            };
            let ptt = |p: &mut Panel| -> Vec<String> {
                p.app.drive_ptt();
                p.sent().into_iter().filter(|c| SAYS.iter().any(|s| c.starts_with(&format!("{s}(")))).collect()
            };
            let press = |p: &mut Panel| {
                p.input("P1", "key3", InputValue::Press(true));
                if toggle {
                    p.input("P1", "key3", InputValue::Press(false));
                }
            };
            let off = ["SetPtt(false)", "SetYaesuPtt(false)"][old];
            let panel = p.app.surface_panel("P1");
            written(&mut p);
            for pass in 0..2 {
                for session in [false, true] {
                    let at = format!("toggle {toggle}, {base} to {layer}, pass {pass}, new session {session}");
                    press(&mut p);
                    let mut keys = [false; 3];
                    keys[old] = true;
                    assert_eq!(panel_keys(&p), keys, "{at}: the old one on");
                    ptt(&mut p);
                    p.app.surface_set_layer(&panel, Some("M".into()), "");
                    p.frame();
                    p.sent();
                    if session {
                        there.session_generation += 1;
                        tx.send(there.clone()).unwrap();
                        p.app.sync_state();
                        assert_eq!(panel_keys(&p), [false; 3], "{at}: the session let go");
                        // The engine let go itself at the new session (`release_all_ptt`).
                        assert_eq!(ptt(&mut p), Vec::<String>::new(), "{at}: nothing to send");
                    }
                    // Not written yet: key 3 shows the old transmitter's PTT and is the new one's.
                    p.input("P1", "key3", InputValue::Press(true));
                    assert_eq!(panel_keys(&p), [false; 3], "{at}: both off");
                    let expected: &[&str] = if session { &[] } else { &[off] };
                    assert_eq!(ptt(&mut p), expected, "{at}: the old one's off and nothing on");
                    p.input("P1", "key3", InputValue::Press(false));
                    assert_eq!(ptt(&mut p), Vec::<String>::new(), "{at}: and nothing after");
                    written(&mut p);
                    press(&mut p);
                    let mut keys = [false; 3];
                    keys[new] = true;
                    assert_eq!(panel_keys(&p), keys, "{at}: written, the new one");
                    assert_eq!(ptt(&mut p), [on], "{at}: and only its on");
                    if toggle {
                        press(&mut p);
                    } else {
                        p.input("P1", "key3", InputValue::Press(false));
                    }
                    assert_eq!(panel_keys(&p), [false; 3], "{at}: off again");
                    ptt(&mut p);
                    p.app.surface_set_layer(&panel, None, "");
                    written(&mut p);
                    p.sent();
                }
            }
        }
    }
}

/// A press that waits stops a transmitter its key shows, also one another key holds: in hold mode,
/// key 4 holds radio 1, the layer makes key 3 the SDR's, and key 3 pressed before the module wrote
/// it switches radio 1 off and keys nothing; key 4's release then sends nothing more. Twice on one
/// app.
#[test]
fn a_press_that_waits_stops_what_another_key_holds() {
    use sdr_remote_logic::state::RadioState;
    const SAYS: [&str; 3] = ["SetPtt", "SetYaesuPtt", "SetYaesu2Ptt"];
    let file = settings_file();
    let text = "option:ptt_toggle:0\nmasterhub:P1:key3:yaesu_ptt\nmasterhub:P1:key4:yaesu_ptt\nlayerkey:P1:key0:M\nready:M\nin:M:masterhub:P1:key3:ptt\n";
    let mut p = Panel::new(&file, text);
    let (tx, rx) = tokio::sync::watch::channel(RadioState::default());
    p.app.state_rx = rx;
    let mut there = RadioState::default();
    (there.connected, there.thetis_configured, there.yaesu_connected, there.session_generation) = (true, true, true, 1);
    tx.send(there).unwrap();
    p.app.sync_state();
    p.app.thetis_ptt_allowed = true;
    p.app.yaesu_present_last = true;
    p.app.save_ptt_config();
    let open = p.app.surface.open_for_test("P1");
    let written = |p: &mut Panel| {
        p.frame();
        if let Some(n) = open.try_iter().map(|(n, _)| n).max() {
            p.app.surface.set_shown_for_test("P1", n);
        }
    };
    let ptt = |p: &mut Panel| -> Vec<String> {
        p.app.drive_ptt();
        p.sent().into_iter().filter(|c| SAYS.iter().any(|s| c.starts_with(&format!("{s}(")))).collect()
    };
    let panel = p.app.surface_panel("P1");
    written(&mut p);
    for pass in 0..2 {
        let at = format!("pass {pass}");
        p.input("P1", "key4", InputValue::Press(true));
        assert_eq!(panel_keys(&p), [false, true, false], "{at}: key 4 holds radio 1");
        assert_eq!(ptt(&mut p), ["SetYaesuPtt(true)"], "{at}");
        p.app.surface_set_layer(&panel, Some("M".into()), "");
        p.frame();
        p.sent();
        p.input("P1", "key3", InputValue::Press(true));
        assert_eq!(panel_keys(&p), [false; 3], "{at}: key 3 shows radio 1's PTT and stops it");
        assert_eq!(ptt(&mut p), ["SetYaesuPtt(false)"], "{at}: and keys nothing");
        p.input("P1", "key3", InputValue::Press(false));
        p.input("P1", "key4", InputValue::Press(false));
        assert_eq!(ptt(&mut p), Vec::<String>::new(), "{at}: nothing after");
        p.app.surface_set_layer(&panel, None, "");
        written(&mut p);
        p.sent();
    }
}

/// A press read so long before it is handled that what the module showed then is no longer kept
/// waits: what it does is not known. Key 3 sets a mode in the base and is the PTT in layer M; the
/// layer goes on and off seven times, each written, and a press of key 3 read before all of it keys
/// nothing and sets no mode. Twice on one app.
#[test]
fn a_press_whose_shown_meaning_is_no_longer_kept_waits() {
    let file = settings_file();
    let mut p = Panel::new(&file, "masterhub:P1:key3:mode_usb\nlayerkey:P1:key0:M\nready:M\nin:M:masterhub:P1:key3:ptt\n");
    p.app.thetis_ptt_allowed = true;
    let open = p.app.surface.open_for_test("P1");
    let written = |p: &mut Panel| {
        p.frame();
        if let Some(n) = open.try_iter().map(|(n, _)| n).max() {
            p.app.surface.set_shown_for_test("P1", n);
        }
    };
    let panel = p.app.surface_panel("P1");
    written(&mut p);
    for pass in 0..2 {
        let (shown, others) = (p.app.surface.shown("P1"), p.app.surface.others("P1"));
        for n in 0..7 {
            p.app.surface_set_layer(&panel, (n % 2 == 0).then(|| "M".to_string()), "");
            written(&mut p);
        }
        assert_eq!(p.app.surface_layer_of("P1").as_deref(), Some("M"), "pass {pass}: in M");
        p.sent();
        p.events.send(SurfaceEvent::Input { serial: "P1".into(), control: "key3".into(), value: InputValue::Press(true), shown, others }).unwrap();
        p.frame();
        assert!(!p.app.thetis_latches.surface, "pass {pass}: no PTT");
        assert!(p.sent().is_empty(), "pass {pass}: and no mode");
        p.input("P1", "key3", InputValue::Press(false));
        p.app.surface_set_layer(&panel, None, "");
        written(&mut p);
        p.sent();
    }
}

/// A Go key without a screen of its own (a knob's press) confirms only a choice that a screen of its
/// panel shows: made and on no screen yet, nothing; read before a screen wrote it and handled after,
/// nothing; written, once. The modules that show it gone, the choice goes too, and Go does nothing,
/// also once they came again unwritten; chosen again then, nothing until they wrote it, and then the
/// frequency chosen, once. Twice on one app.
#[test]
fn a_go_key_without_a_screen_confirms_only_what_its_panel_shows() {
    let file = settings_file();
    let mut p = Panel::new(&file, &format!("{ULTRABEAM}masterhub:K1:knobpress0:ultrabeam_go\n"));
    let open = ["P1", "D1"].map(|serial| (serial, p.app.surface.open_for_test(serial)));
    let written = |p: &mut Panel| {
        p.frame();
        for (serial, rx) in &open {
            if let Some(n) = rx.try_iter().map(|(n, _)| n).max() {
                p.app.surface.set_shown_for_test(serial, n);
            }
        }
    };
    let ub = |p: &mut Panel| p.sent().into_iter().filter(|c| c.starts_with("UbSet")).count();
    written(&mut p);
    for pass in 0..2 {
        p.app.ub_frequency_khz = 14_200;
        p.turn("knob1", 1);
        p.frame();
        p.press("K1", "knobpress0");
        assert_eq!(ub(&mut p), 0, "pass {pass}: the choice on no screen of the panel yet");
        // Read before P1 and D1 wrote the choice and handled after they did: as it was read.
        let (shown, others) = (p.app.surface.shown("K1"), p.app.surface.others("K1"));
        written(&mut p);
        for down in [true, false] {
            let value = InputValue::Press(down);
            p.events.send(SurfaceEvent::Input { serial: "K1".into(), control: "knobpress0".into(), value, shown, others: others.clone() }).unwrap();
        }
        p.frame();
        assert_eq!(ub(&mut p), 0, "pass {pass}: read before a screen showed it, Go does nothing");
        p.press("K1", "knobpress0");
        assert_eq!(ub(&mut p), 1, "pass {pass}: on a screen, Go goes");
        written(&mut p);
        // Another choice on both screens, and then the modules that show it go (which lets go of the
        // choice) and come again without a write: Go does nothing, before and after they came.
        p.turn("knob1", 1);
        written(&mut p);
        for serial in ["P1", "D1"] {
            p.events.send(SurfaceEvent::Gone { serial: serial.into() }).unwrap();
        }
        p.frame();
        assert_eq!(p.app.ub_chosen, None, "pass {pass}: a module that goes takes the choice with it");
        p.press("K1", "knobpress0");
        assert_eq!(ub(&mut p), 0, "pass {pass}: the screens that showed it gone, Go does nothing");
        for (serial, module) in [("P1", Module::Keypad), ("D1", Module::Dial)] {
            p.events.send(SurfaceEvent::Appeared { serial: serial.into(), module, software_ok: true }).unwrap();
        }
        p.frame();
        p.press("K1", "knobpress0");
        assert_eq!(ub(&mut p), 0, "pass {pass}: come again and not written, nor then");
        // Chosen again while the screens that came back confirmed nothing yet: Go does nothing; once
        // they wrote it, Go sends that frequency, once.
        p.turn("knob1", 1);
        p.frame();
        let chosen = p.app.ub_chosen.expect("chosen again").0;
        p.press("K1", "knobpress0");
        assert_eq!(ub(&mut p), 0, "pass {pass}: chosen again, on no screen yet");
        written(&mut p);
        p.press("K1", "knobpress0");
        let go: Vec<String> = p.sent().into_iter().filter(|c| c.starts_with("UbSet")).collect();
        assert_eq!(go.len(), 1, "pass {pass}: {go:?}");
        assert!(go[0].starts_with(&format!("UbSetFrequency({chosen}, ")), "pass {pass}: the frequency chosen, {chosen}: {go:?}");
        p.app.ub_chosen = None;
        written(&mut p);
    }
}

/// "Shown" is what the module wrote, not what was made for it: after a swipe, a knob's press at a
/// place does nothing until the module has everything of that swipe on it, also frames later; one
/// output short is not enough. An Ultrabeam frequency made for a zone and not written yet is not
/// confirmed by a tap; written, it is. Twice on one app.
#[test]
fn a_press_waits_for_the_module_to_have_written_what_it_shows() {
    let file = settings_file();
    let mut text = String::from("option:layered_displays:1\noption:keep_by_choice:1\nlayerkey:N4:key0:L\nready:L:N4\nin:L:n4pro:N4:knob2:ultrabeam_step\n");
    for n in [0, 1, 3, 4, 5] {
        text += &format!("in:L:n4pro:N4:knob{n}:drive\n");
    }
    for n in 0..6 {
        text += &format!("in:L:display:N4:knob{n}:N4:strip{n}\n");
    }
    text += "in:L:n4pro:N4:knobpress4:anf_toggle\n";
    let mut p = Panel::new(&file, &text);
    p.app.surface_modules.push(("N4".into(), Module::N4Pro, true));
    let open = p.app.surface.open_for_test("N4");
    let panel = p.app.surface_panel("N4");
    p.app.surface_set_layer(&panel, Some("L".into()), "");
    // Everything sent so far written; the number of the last.
    let written = |p: &mut Panel| {
        p.frame();
        let last = open.try_iter().map(|(n, _)| n).max();
        if let Some(n) = last {
            p.app.surface.set_shown_for_test("N4", n);
        }
        last
    };
    written(&mut p);
    let ub = |sent: &[String]| sent.iter().filter(|c| c.starts_with("UbSet")).cloned().collect::<Vec<_>>();
    for pass in 0..2 {
        p.sent();
        // Places 1 to 4 on the knobs: the fourth knob's press is that of place 4.
        p.input("N4", "swipe", InputValue::Relative(-12));
        let last = open.try_iter().map(|(n, _)| n).max().expect("the swipe shows");
        for _ in 0..3 {
            p.frame();
        }
        p.press("N4", "knobpress3");
        assert_eq!(p.sent(), Vec::<String>::new(), "pass {pass}: nothing written yet");
        p.app.surface.set_shown_for_test("N4", last - 1);
        p.press("N4", "knobpress3");
        assert_eq!(p.sent(), Vec::<String>::new(), "pass {pass}: one output short");
        p.app.surface.set_shown_for_test("N4", last);
        p.press("N4", "knobpress3");
        assert!(!p.sent().is_empty(), "pass {pass}: written, the press of its place goes");
        p.input("N4", "swipe", InputValue::Relative(12));
        written(&mut p);
        p.sent();
        // A frequency chosen on the third zone, made and not written: a tap confirms nothing.
        p.app.ub_frequency_khz = 14_200;
        p.input("N4", "knob2", InputValue::Relative(2));
        p.frame();
        p.press("N4", "strip2");
        assert_eq!(ub(&p.sent()), Vec::<String>::new(), "pass {pass}: not on the zone yet");
        written(&mut p);
        p.press("N4", "strip2");
        assert_eq!(ub(&p.sent()), ["UbSetFrequency(14250, 1)"], "pass {pass}: on the zone, it confirms");
        written(&mut p);
    }
}

/// A press of a place between a swipe and the panel showing where the list went does nothing: in
/// one go with the swipe, a tap on a zone neither confirms the Ultrabeam frequency it showed nor
/// does the band key of the place it is at now, and a knob's press does not what its place has.
/// Once the panel showed it, the same tap does what is shown there. A swipe at an end that moves
/// nothing holds no press up, and a key that is no place goes on. Twice on one app.
#[test]
fn a_press_between_a_swipe_and_the_panel_showing_it_does_nothing() {
    let file = settings_file();
    let mut text = String::from("option:layered_displays:1\noption:keep_by_choice:1\nlayerkey:N4:key0:L\nready:L:N4\nin:L:n4pro:N4:knob2:ultrabeam_step\n");
    for n in [0, 1, 3, 4, 5] {
        text += &format!("in:L:n4pro:N4:knob{n}:drive\n");
    }
    for n in 0..6 {
        text += &format!("in:L:display:N4:knob{n}:N4:strip{n}\n");
    }
    text += "in:L:n4pro:N4:strip4:ultrabeam_20m\nin:L:n4pro:N4:knobpress4:anf_toggle\nin:L:n4pro:N4:key1:nr_toggle\n";
    let mut p = Panel::new(&file, &text);
    p.app.surface_modules.push(("N4".into(), Module::N4Pro, true));
    let panel = p.app.surface_panel("N4");
    p.app.surface_set_layer(&panel, Some("L".into()), "");
    p.frame();
    let send = |p: &Panel, control: &str, value: InputValue| p.events.send(SurfaceEvent::Input { serial: "N4".into(), control: control.into(), value, shown: p.app.surface.shown("N4"), others: p.app.surface.others("N4") }).unwrap();
    // A swipe and a press of `control`, in one go.
    let swipe_and_press = |p: &mut Panel, units: i8, control: &str| {
        p.mark("N4");
        send(p, "swipe", InputValue::Relative(units));
        send(p, control, InputValue::Press(true));
        send(p, control, InputValue::Press(false));
        p.frame();
        p.sent()
    };
    let ub = |sent: &[String]| sent.iter().filter(|c| c.starts_with("UbSet")).cloned().collect::<Vec<_>>();
    for pass in 0..2 {
        // A frequency being chosen on the third zone; a tap on it in one go with a swipe.
        p.app.ub_frequency_khz = 14_200;
        p.input("N4", "knob2", InputValue::Relative(2));
        p.frame();
        p.sent();
        assert_eq!(ub(&swipe_and_press(&mut p, -12, "strip2")), Vec::<String>::new(), "pass {pass}: not what the zone showed");
        assert_eq!(ub(&swipe_and_press(&mut p, 12, "strip1")), Vec::<String>::new(), "pass {pass}: nor what the zone it is on now");
        // Shown again: the zone the choice is on confirms it.
        p.press("N4", "strip2");
        assert_eq!(ub(&p.sent()), ["UbSetFrequency(14250, 1)"], "pass {pass}: shown, it confirms");
        // The band key of the fifth place, at the fourth zone after one place on: not before it is shown.
        assert_eq!(ub(&swipe_and_press(&mut p, -12, "strip3")), Vec::<String>::new(), "pass {pass}: a band key not shown yet");
        p.press("N4", "strip3");
        assert_eq!(ub(&p.sent()), ["UbSetFrequency(14175, 1)"], "pass {pass}: shown, the band key goes");
        // A knob's press: what its place has only once shown.
        p.input("N4", "swipe", InputValue::Relative(12));
        p.frame();
        p.sent();
        assert_eq!(swipe_and_press(&mut p, -12, "knobpress3"), Vec::<String>::new(), "pass {pass}: a knob's press not shown yet");
        p.press("N4", "knobpress3");
        assert!(!p.sent().is_empty(), "pass {pass}: shown, the press of its place goes");
        // At the end a swipe further moves nothing: the press of the place on the third knob, the
        // fifth, goes in one go with it.
        p.input("N4", "swipe", InputValue::Relative(-88));
        p.frame();
        p.sent();
        assert!(!swipe_and_press(&mut p, -12, "knobpress2").is_empty(), "pass {pass}: a swipe that moved nothing");
        p.input("N4", "swipe", InputValue::Relative(12));
        p.frame();
        p.sent();
        // A key that is no place goes on in one go with a swipe.
        assert!(!swipe_and_press(&mut p, 12, "key1").is_empty(), "pass {pass}: a key that is no place");
        p.frame();
    }
}

/// The ring of a knob keeps the brightness set for it on the tab whatever place the list puts on
/// it; its colour goes with the place, also of a place with a press alone or with nothing yet. The
/// places go round four colours, so the four knobs never show one twice and the one that goes out
/// at one end comes in at the other. Twice on one app.
#[test]
fn a_ring_keeps_its_brightness_and_the_places_go_round_four_colours() {
    use sdr_remote_logic::panel_leds::PAIR_COLOURS;
    let file = settings_file();
    let mut text = String::from("option:layered_displays:1\noption:keep_by_choice:1\nlayerkey:N4:key0:L\nready:L:N4\nin:L:led:N4:knob0:80\nin:L:led:N4:knob3:20\n");
    for n in [0, 1, 2, 4] {
        text += &format!("in:L:n4pro:N4:knob{n}:drive\nin:L:display:N4:knob{n}:N4:strip{n}\n");
    }
    text += "in:L:n4pro:N4:knobpress5:nr_toggle\n";
    let mut p = Panel::new(&file, &text);
    p.app.surface_modules.push(("N4".into(), Module::N4Pro, true));
    let panel = p.app.surface_panel("N4");
    p.app.surface_set_layer(&panel, Some("L".into()), "");
    let rings = |p: &mut Panel| {
        p.frame();
        p.app.surface_memory.sent.leds["N4"].clone()
    };
    let colours = |r: &[([u8; 3], u8)]| r.iter().map(|x| x.0).collect::<Vec<_>>();
    let start = rings(&mut p);
    assert_eq!(colours(&start), PAIR_COLOURS[..4], "places 0 to 3, knob3 with nothing yet in its own");
    for pass in 0..2 {
        p.input("N4", "swipe", InputValue::Relative(-88));
        let end = rings(&mut p);
        assert_eq!((end[0].1, end[3].1), (start[0].1, start[3].1), "pass {pass}: the brightness of each ring stays: {start:?} {end:?}");
        assert_ne!(start[0].1, start[3].1, "pass {pass}: and they differ");
        // Places 2 to 5 on the four knobs: place 4 that of place 0, place 5 (a press alone) that of place 1.
        assert_eq!(colours(&end), [PAIR_COLOURS[2], PAIR_COLOURS[3], PAIR_COLOURS[0], PAIR_COLOURS[1]], "pass {pass}: the four colours round");
        p.input("N4", "swipe", InputValue::Relative(88));
        assert_eq!(rings(&mut p), start, "pass {pass}: back as they were");
    }
}

/// Two places shown on one zone are one pair, but each ring shows the colour of its own place: the
/// pair takes the colour of its first place, and the other place keeps its own. Twice on one app.
#[test]
fn two_places_on_one_zone_keep_each_its_own_colour() {
    use sdr_remote_logic::panel_leds::PAIR_COLOURS;
    let file = settings_file();
    let mut text = String::from("option:layered_displays:1\noption:keep_by_choice:1\nlayerkey:N4:key0:L\nready:L:N4\n");
    for n in 0..5 {
        text += &format!("in:L:n4pro:N4:knob{n}:drive\n");
    }
    for (n, zone) in [(0, 0), (1, 1), (2, 2), (3, 3), (4, 1)] {
        text += &format!("in:L:display:N4:knob{n}:N4:strip{zone}\n");
    }
    let mut p = Panel::new(&file, &text);
    p.app.surface_modules.push(("N4".into(), Module::N4Pro, true));
    let panel = p.app.surface_panel("N4");
    p.app.surface_set_layer(&panel, Some("L".into()), "");
    let colours = |p: &mut Panel| {
        p.frame();
        p.app.surface_memory.sent.leds["N4"].iter().map(|x| x.0).collect::<Vec<_>>()
    };
    assert_eq!(colours(&mut p), PAIR_COLOURS[..4], "places 0 to 3");
    for pass in 0..2 {
        p.input("N4", "swipe", InputValue::Relative(-88));
        // Places 1 to 4 on the four knobs: place 4, on the zone of place 1, that of place 0.
        assert_eq!(colours(&mut p), [PAIR_COLOURS[1], PAIR_COLOURS[2], PAIR_COLOURS[3], PAIR_COLOURS[0]], "pass {pass}: places 1 to 4");
        p.input("N4", "swipe", InputValue::Relative(88));
        assert_eq!(colours(&mut p), PAIR_COLOURS[..4], "pass {pass}: back");
    }
}

/// The list kept where it was: over a place removed while it is at the end (it goes no further
/// than the end there is) and the place made again (at the end again), and over a new session
/// that the module was there through: the same places on the knobs, and an Ultrabeam frequency a
/// zone showed in the session before is not confirmed by a tap before the panel shows again; one
/// chosen in the new session is. Twice on one app.
#[test]
fn a_swiped_list_holds_over_a_place_removed_and_a_new_session() {
    use sdr_remote_logic::state::RadioState;
    let file = settings_file();
    let mut text = String::from("option:layered_displays:1\noption:keep_by_choice:1\nlayerkey:N4:key0:L\nready:L:N4\nin:L:n4pro:N4:knob2:ultrabeam_step\n");
    for n in [0, 1, 3, 4, 5] {
        text += &format!("in:L:n4pro:N4:knob{n}:drive\n");
    }
    for n in 0..6 {
        text += &format!("in:L:display:N4:knob{n}:N4:strip{n}\n");
    }
    let mut p = Panel::new(&file, &text);
    p.app.surface_modules.push(("N4".into(), Module::N4Pro, true));
    let (tx, rx) = tokio::sync::watch::channel(RadioState::default());
    p.app.state_rx = rx;
    let mut there = RadioState::default();
    (there.connected, there.ub_connected, there.ub_frequency_khz) = (true, true, 14_200);
    tx.send(there.clone()).unwrap();
    p.app.sync_state();
    let panel = p.app.surface_panel("N4");
    p.app.surface_set_layer(&panel, Some("L".into()), "");
    let last = |p: &mut Panel| {
        p.app.surface_memory.moved.clear();
        p.input("N4", "knob3", InputValue::Relative(1));
        p.app.surface_memory.moved.keys().map(|(_, c)| c.clone()).collect::<Vec<_>>()
    };
    let ub = |p: &mut Panel| p.sent().into_iter().filter(|c| c.starts_with("UbSet")).collect::<Vec<_>>();
    let shown = |p: &Panel| p.app.surface_memory.ub_shown.get(&("N4".to_string(), "strip0".to_string())).copied();
    for pass in 0..2 {
        p.input("N4", "swipe", InputValue::Relative(-88));
        assert_eq!(last(&mut p), ["knob5"], "pass {pass}: at the end");
        let five = p.app.surface_config.mappings.iter().position(|m| m.control == "knob5").unwrap();
        let place = p.app.surface_config.mappings.remove(five);
        assert_eq!(last(&mut p), ["knob4"], "pass {pass}: no further than the end there is");
        p.app.surface_config.mappings.push(place);
        assert_eq!(last(&mut p), ["knob5"], "pass {pass}: at the end again");
        // The Ultrabeam's place on the first knob: a frequency chosen, shown on its zone.
        p.input("N4", "knob0", InputValue::Relative(2));
        p.frame();
        assert_eq!(shown(&p), Some(Some(14_250)), "pass {pass}: shown on the first zone");
        p.sent();
        there.session_generation += 1;
        tx.send(there.clone()).unwrap();
        p.app.sync_state();
        // The same frequency chosen again in the new session and the zone tapped, in one go before
        // the panel shows again: what the zone shows is of the session before, and confirms nothing.
        let shown = p.mark("N4");
        for (control, value) in [("knob0", InputValue::Relative(2)), ("strip0", InputValue::Press(true)), ("strip0", InputValue::Press(false))] {
            p.events.send(SurfaceEvent::Input { serial: "N4".into(), control: control.into(), value, shown, others: p.app.surface.others("N4") }).unwrap();
        }
        p.frame();
        assert!(p.app.ub_chosen.is_some(), "pass {pass}: chosen again");
        assert_eq!(ub(&mut p), Vec::<String>::new(), "pass {pass}: nothing shown in the session before confirmed");
        p.app.ub_chosen = None;
        p.frame();
        assert_eq!(last(&mut p), ["knob5"], "pass {pass}: the same place after a new session");
        p.input("N4", "knob0", InputValue::Relative(2));
        p.frame();
        p.press("N4", "strip0");
        assert_eq!(ub(&mut p), ["UbSetFrequency(14250, 0)"], "pass {pass}: one chosen in the new session confirmed");
        p.input("N4", "swipe", InputValue::Relative(88));
    }
}

/// A function dragged off a control in the drawing is taken away as the list's remove button does:
/// its own in the layer that is on, at the place a swiped knob is at, the file saved and a held PTT
/// let go; what it takes from the layer above stays, and nothing goes while a key is learned.
/// Twice on one app.
#[test]
fn a_function_dragged_off_a_control_is_taken_away() {
    let file = settings_file();
    let mut text = String::from("n4pro:N4:key2:nr_toggle\nmasterhub:P1:key2:mute_all\nmasterhub:P1:key3:ptt\nmasterhub:P1:key0:anf_toggle\nlayerkey:N4:key0:L\nready:L:N4\n");
    for (n, f) in ["drive", "tx_gain", "nr_level", "vfo_a_volume", "rx2_nr_level", "master_volume"].iter().enumerate() {
        text += &format!("in:L:n4pro:N4:knob{n}:{f}\n");
    }
    let mut p = Panel::new(&file, &text);
    p.app.surface_modules.push(("N4".into(), Module::N4Pro, true));
    let keypad = p.app.surface_panel("P1");
    let n4 = p.app.surface_panel("N4");
    let of = |p: &Panel, knob: &str| p.app.surface_config.function_of("n4pro", "N4", knob, Some("L"));
    for pass in 0..2 {
        // The keypad's own key in the base, with the PTT held: taken away, the PTT let go, saved.
        p.app.surface_shown_panel = keypad.clone();
        p.input("P1", "key3", InputValue::Press(true));
        assert!(p.app.thetis_latches.surface, "pass {pass}: it transmits");
        assert!(p.app.surface_take_off("P1", "key0"), "pass {pass}: taken off");
        assert_eq!(p.app.surface_config.function_of("masterhub", "P1", "key0", None), None, "pass {pass}");
        assert!(!p.app.thetis_latches.surface, "pass {pass}: the PTT let go");
        assert!(std::fs::read_to_string(super::surface_screen::surface_file().unwrap()).unwrap_or_default().contains("masterhub:P1:key3:ptt") && !std::fs::read_to_string(super::surface_screen::surface_file().unwrap()).unwrap_or_default().contains("P1:key0:anf_toggle"), "pass {pass}: saved");
        p.input("P1", "key3", InputValue::Press(false));
        assert!(!p.app.surface_take_off("P1", "key0"), "pass {pass}: nothing left to take");
        // Another module with a key of the same name in the same layer: only the one dragged goes.
        assert!(p.app.surface_take_off("P1", "key2"), "pass {pass}: the keypad's key2");
        assert_eq!((p.app.surface_config.function_of("masterhub", "P1", "key2", None), p.app.surface_config.function_of("n4pro", "N4", "key2", None)), (None, Some(RadioFunction::NrToggle)), "pass {pass}: the N4's key2 stays");
        assert!(p.app.surface_config.set_in(None, "masterhub", "P1", "key2", RadioFunction::MuteAll));
        // While a key is learned: nothing goes, and it says why.
        p.app.surface_learning = true;
        let before = p.app.surface_config.clone();
        assert!(!p.app.surface_take_off("P1", "key3"), "pass {pass}: learning");
        assert_eq!((&p.app.surface_config, p.app.surface_learn_note.clone()), (&before, rust_i18n::t!("screen_drop_busy").to_string()), "pass {pass}");
        p.app.surface_learning = false;
        p.app.surface_learn_note.clear();
        // The N4 in L, swiped two places on: knob0 is the place knob2.
        p.app.surface_shown_panel = n4.clone();
        p.app.surface_set_layer(&n4, Some("L".into()), "");
        p.frame();
        p.input("N4", "swipe", InputValue::Relative(-44));
        assert!(p.app.surface_take_off("N4", "knob0"), "pass {pass}: the place it is at");
        assert_eq!((of(&p, "knob2"), of(&p, "knob0")), (None, Some(RadioFunction::Drive)), "pass {pass}: knob2 taken, knob0 kept");
        p.input("N4", "swipe", InputValue::Relative(88));
        // In the base knob0 has nothing of its own: L's function on it stays.
        p.app.surface_set_layer(&n4, None, "");
        assert!(!p.app.surface_take_off("N4", "knob0"), "pass {pass}: nothing of its own in the base");
        assert_eq!(of(&p, "knob0"), Some(RadioFunction::Drive), "pass {pass}: another layer's stays");
        // Back for the next pass.
        assert!(p.app.surface_config.set_in(None, "masterhub", "P1", "key0", RadioFunction::AnfToggle));
        assert!(p.app.surface_config.set_in(Some("L"), "n4pro", "N4", "knob2", RadioFunction::NrLevel));
    }
}

/// The drawing adds what the tab adds, the same way: a function on the list's "+" goes on a new
/// place after the last (a turn with its zone showing it, a press, a meter on a zone), refused
/// while a key is learned; a layer's key being learned is the control clicked, and a screen
/// clicked while the new layer is set up is chosen as its press on the panel is. Twice on one app.
#[test]
fn the_drawing_adds_a_place_and_a_layer() {
    let file = settings_file();
    let text = "layerkey:N4:key0:T\nn4pro:N4:key6:anf_toggle\nin:T:n4pro:N4:knob1:drive\nready:T:N4\n";
    let mut p = Panel::new(&file, text);
    p.app.surface_modules.push(("N4".into(), Module::N4Pro, true));
    let panel = p.app.surface_panel("N4");
    p.app.surface_shown_panel = panel.clone();
    let start = p.app.surface_config.clone();
    let of = |p: &Panel, c: &str| p.app.surface_config.function_of("n4pro", "N4", c, Some("T"));
    for pass in 0..2 {
        p.app.surface_set_layer(&panel, Some("T".into()), "");
        assert!(p.app.surface_add_place("N4", RadioFunction::TxGain), "pass {pass}: a turn");
        assert_eq!((of(&p, "knob4"), p.app.surface_config.display_in("N4", "knob4", Some("T")).map(|d| d.screen.as_str())), (Some(RadioFunction::TxGain), Some("strip4")), "pass {pass}");
        assert!(p.app.surface_add_place("N4", RadioFunction::AnfToggle), "pass {pass}: a press");
        assert_eq!((of(&p, "strip5"), of(&p, "knobpress5")), (Some(RadioFunction::AnfToggle), None), "pass {pass}: on its zone");
        assert!(p.app.surface_add_place("N4", RadioFunction::Rx1Meter), "pass {pass}: a meter");
        assert_eq!(of(&p, "strip6"), Some(RadioFunction::Rx1Meter), "pass {pass}");
        p.app.surface_learning = true;
        let before = p.app.surface_config.clone();
        assert!(!p.app.surface_add_place("N4", RadioFunction::Drive), "pass {pass}: learning");
        assert_eq!((&p.app.surface_config, p.app.surface_learn_note.clone()), (&before, rust_i18n::t!("screen_drop_busy").to_string()), "pass {pass}");
        p.app.surface_learning = false;
        p.app.surface_learn_note.clear();
        // A layer's key on a place of T's list is refused, as on the panel: it would move with a
        // swipe. Nothing learned, it says why, and the learning goes on.
        let before = p.app.surface_config.clone();
        p.app.surface_learning_layer_key = Some(super::surface_screen::LearningKey::Layer("Y".into()));
        p.app.surface_window_click("N4", "knobpress2");
        assert_eq!((&p.app.surface_config, p.app.surface_learn_note.clone()), (&before, rust_i18n::t!("screen_place_functions_only").to_string()), "pass {pass}: refused on the list");
        assert!(p.app.surface_learning_layer_key.is_some(), "pass {pass}: still learning");
        p.app.surface_learning_layer_key = None;
        p.app.surface_learn_note.clear();
        // A new layer under the base: its key clicked in the drawing, then a screen chosen there.
        p.app.surface_set_layer(&panel, None, "");
        p.app.surface_learning_layer_key = Some(super::surface_screen::LearningKey::Layer("X".into()));
        p.app.surface_window_click("N4", "key5");
        assert_eq!(p.app.surface_config.layer_key_of("n4pro", "N4", "key5", None).as_deref(), Some("X"), "pass {pass}: its key");
        assert!(p.app.surface_learning_layer_key.is_none(), "pass {pass}: learned");
        p.app.surface_set_layer(&panel, Some("X".into()), "");
        assert!(!p.app.surface_config.is_ready(Some("X"), &|m| m == "N4"), "pass {pass}: being set up");
        let chosen = |p: &Panel| p.app.surface_setup_choice.get(&("N4".to_string(), "key6".to_string())).copied();
        assert_eq!(chosen(&p), None, "pass {pass}");
        p.app.surface_window_click("N4", "key6");
        let first = chosen(&p);
        assert!(first.is_some(), "pass {pass}: chosen as a press on the panel chooses");
        p.app.surface_window_click("N4", "key6");
        assert_eq!(chosen(&p), first.map(|c| !c), "pass {pass}: and once more the other way");
        p.app.surface_window_click("N4", "key7");
        assert_eq!(p.app.surface_setup_choice.get(&("N4".to_string(), "key7".to_string())), None, "pass {pass}: nothing to choose there");
        p.app.surface_setup_choice.clear();
        p.app.surface_set_layer(&panel, None, "");
        p.app.surface_config = start.clone();
    }
}

/// Every learning lives in the drawing: while it is drawn each stays, its note too (a function, a
/// function on a new place, a layer key, the way back, a screen chosen, a carousel's key); a frame
/// without it stops each, and the note goes. The MIDI tab draws nothing of it. Twice on one app.
#[test]
fn every_learning_lives_in_the_drawing() {
    use super::surface_screen::LearningKey;
    let file = settings_file();
    let mut p = Panel::new(&file, "layerkey:N4:key0:T\nin:T:n4pro:N4:knob1:drive\nready:T:N4\n");
    p.app.surface_modules.push(("N4".into(), Module::N4Pro, true));
    let running = |p: &Panel| {
        [
            p.app.surface_learning,
            p.app.surface_learn_new_place,
            p.app.surface_learning_layer_key.is_some(),
            p.app.surface_learning_back.is_some(),
            p.app.surface_picking_display.is_some(),
            p.app.surface_picking_carousel.is_some(),
        ]
    };
    for pass in 0..2 {
        for one in 0..6 {
            match one {
                0 => p.app.surface_learning = true,
                1 => (p.app.surface_learning, p.app.surface_learn_new_place) = (true, true),
                2 => p.app.surface_learning_layer_key = Some(LearningKey::Layer("X".into())),
                3 => p.app.surface_learning_back = Some("T".into()),
                4 => p.app.surface_picking_display = Some((Some("T".into()), "N4".into(), "knob1".into())),
                _ => p.app.surface_picking_carousel = Some(("N4".into(), super::surface_screen::CarouselPick::Show)),
            }
            let was = running(&p);
            p.app.surface_learn_note = "only functions".into();
            for frame in 0..2 {
                p.app.surface_window.shown = true;
                p.frame();
                assert_eq!(running(&p), was, "pass {pass}, {one}, frame {frame}: kept while the drawing is drawn");
                assert_eq!(p.app.surface_learn_note, "only functions", "pass {pass}, {one}: its note kept");
            }
            // The MIDI tab drawn instead: it shows none of it, so all of it stops.
            let ctx = egui::Context::default();
            let _ = ctx.run(egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| p.app.render_surface_section(ui));
            });
            p.frame();
            assert_eq!(running(&p), [false; 6], "pass {pass}, {one}: the drawing not drawn, stopped");
            assert!(p.app.surface_learn_note.is_empty(), "pass {pass}, {one}: the note gone");
        }
    }
}

/// A question about a change is drawn only in the panel window: while the window is drawn it
/// stays, frame after frame; a frame without it and the question goes, and what it held back is
/// not made. Twice.
#[test]
fn a_question_nobody_shows_goes() {
    let file = settings_file();
    let tree = "carousel:n4pro:N4:knob0:on:A,A/B,C\nin:A:keep:N4:key0\nin:A/B:keep:N4:key1\nready:A:N4\nready:A/B:N4\nready:C:N4\n";
    let mut p = Panel::new(&file, tree);
    p.app.surface_modules.push(("N4".into(), Module::N4Pro, true));
    p.app.surface_shown_panel = p.app.surface_panel("N4");
    let before = p.app.surface_config.clone();
    for pass in 0..2 {
        p.app.surface_window_cut(WindowCut::Carousel { serial: "N4".into(), knob: Some("knob0".into()), list: vec!["A/B".into(), "C".into()] });
        assert!(p.app.surface_cut_ask.is_some(), "pass {pass}: asked, A would be cut off");
        for frame in 0..2 {
            p.app.surface_window.shown = true;
            p.frame();
            assert!(p.app.surface_cut_ask.is_some(), "pass {pass}, frame {frame}: the window shows it");
        }
        p.frame();
        assert!(p.app.surface_cut_ask.is_none(), "pass {pass}: not drawn, gone");
        assert_eq!(p.app.surface_config, before, "pass {pass}: nothing made");
    }
}

/// The question whether a group may go lives in the panel window too: while the window is drawn it
/// stays; a frame without it and it goes, the group kept. Twice.
#[test]
fn a_group_removal_asked_goes_without_the_window() {
    let file = settings_file();
    let mut p = Panel::new(&file, "group:Vol:P1:key1\nmember:Vol:K1:knob0:P1:key5:rx1_volume\n");
    for pass in 0..2 {
        p.app.surface_group_removing = Some("Vol".into());
        for frame in 0..2 {
            p.app.surface_window.shown = true;
            p.frame();
            assert_eq!(p.app.surface_group_removing.as_deref(), Some("Vol"), "pass {pass}, frame {frame}: the window shows it");
        }
        p.frame();
        assert!(p.app.surface_group_removing.is_none(), "pass {pass}: not drawn, gone");
        assert!(p.app.surface_config.groups.iter().any(|g| g.name == "Vol"), "pass {pass}: the group kept");
    }
}

/// A place of the swipe list dragged in the drawing goes where it was let go in the layer that is
/// on, with what shows where, and the file is saved; a place not in the list moves nothing. Twice.
#[test]
fn a_place_dragged_in_the_drawing_goes_to_its_place() {
    let file = settings_file();
    let text = "layerkey:N4:key0:T\nin:T:n4pro:N4:knob1:drive\nin:T:n4pro:N4:knob5:nr_level\nin:T:display:N4:knob5:N4:strip5\nin:T:n4pro:N4:knob6:master_volume\nin:T:n4pro:N4:key4:ptt\nready:T:N4\n";
    let mut p = Panel::new(&file, text);
    p.app.surface_modules.push(("N4".into(), Module::N4Pro, true));
    let panel = p.app.surface_panel("N4");
    p.app.surface_shown_panel = panel.clone();
    p.app.surface_set_layer(&panel, Some("T".into()), "");
    let of = |p: &Panel, k: &str| p.app.surface_config.function_of("n4pro", "N4", k, Some("T"));
    // A PTT held, a screen being chosen and an inverse being typed in the drawing, before a change
    // of places: after it the PTT is let go and the other two are gone, for a place may now hold
    // another function.
    let held = |p: &mut Panel| {
        p.input("N4", "key4", InputValue::Press(true));
        assert!(p.app.thetis_latches.surface, "it transmits");
        p.app.surface_picking_display = Some((Some("T".into()), "N4".into(), "knob1".into()));
        let m = p.app.surface_config.mappings.iter().find(|m| m.control == "knob1" || m.control == "knob2").expect("a mapping").clone();
        p.app.surface_window.inverse = Some(super::surface_screen::InverseEdit::of(&m));
        p.app.surface_inverse_edit = Some(super::surface_screen::InverseEdit::of(&m));
    };
    let let_go = |p: &mut Panel, at: &str| {
        assert!(!p.app.thetis_latches.surface, "{at}: the PTT let go");
        assert!(p.app.surface_picking_display.is_none() && p.app.surface_window.inverse.is_none() && p.app.surface_inverse_edit.is_none(), "{at}: choosing and typing gone, in the list too");
        p.input("N4", "key4", InputValue::Press(false));
    };
    for pass in 0..2 {
        held(&mut p);
        p.app.surface_move_place("N4", 5, 0);
        let_go(&mut p, &format!("pass {pass}: moved"));
        assert_eq!((of(&p, "knob0"), of(&p, "knob2"), of(&p, "knob5"), of(&p, "knob6")), (Some(RadioFunction::NrLevel), Some(RadioFunction::Drive), None, Some(RadioFunction::MasterVolume)), "pass {pass}");
        let saved = std::fs::read_to_string(super::surface_screen::surface_file().unwrap()).unwrap_or_default();
        assert!(saved.contains("in:T:display:N4:knob0:N4:strip0") && saved.contains("in:T:n4pro:N4:knob0:nr_level"), "pass {pass}: saved\n{saved}");
        p.app.surface_move_place("N4", 0, 5);
        assert_eq!((of(&p, "knob1"), of(&p, "knob5")), (Some(RadioFunction::Drive), Some(RadioFunction::NrLevel)), "pass {pass}: back");
        let before = p.app.surface_config.clone();
        p.app.surface_move_place("N4", 0, 9);
        assert_eq!(p.app.surface_config, before, "pass {pass}: no such place");
        // Dragged out of the row: the second place goes, the ones after it up one, saved.
        held(&mut p);
        p.app.surface_remove_place("N4", 1);
        let_go(&mut p, &format!("pass {pass}: taken away"));
        assert_eq!((of(&p, "knob1"), of(&p, "knob4"), of(&p, "knob5")), (None, Some(RadioFunction::NrLevel), Some(RadioFunction::MasterVolume)), "pass {pass}: out");
        assert!(std::fs::read_to_string(super::surface_screen::surface_file().unwrap()).unwrap_or_default().contains("in:T:display:N4:knob4:N4:strip4"), "pass {pass}: saved");
        p.app.surface_config = SurfaceConfig::parse(text).0;
    }
}

/// "Show on" in the drawing: a click on a turning control with a function of its own starts
/// choosing its screen, and a click on a screen is that screen, at the place the list is at, as a
/// touch on the panel is; a click on the control itself stops it, nothing chosen. A knob without a
/// function of its own does not start it; a click on a key opens its inverse to type. Twice on one
/// app.
#[test]
fn show_on_is_chosen_by_clicks_in_the_drawing() {
    let file = settings_file();
    let text = "layerkey:N4:key0:T\nin:T:n4pro:N4:knob1:drive\nin:T:n4pro:N4:knob2:tx_gain\nin:T:n4pro:N4:knob5:nr_level\nin:T:n4pro:N4:key3:anf_toggle\nin:T:n4pro:N4:key4:ptt\nready:T:N4\n";
    let mut p = Panel::new(&file, text);
    p.app.surface_modules.push(("N4".into(), Module::N4Pro, true));
    let panel = p.app.surface_panel("N4");
    p.app.surface_shown_panel = panel.clone();
    p.app.surface_set_layer(&panel, Some("T".into()), "");
    p.frame();
    let shown = |p: &Panel, knob: &str| p.app.surface_config.display_in("N4", knob, Some("T")).map(|d| d.screen.clone());
    for pass in 0..2 {
        p.app.surface_window_click("N4", "knob1");
        assert_eq!(p.app.surface_picking_display, Some((Some("T".into()), "N4".into(), "knob1".into())), "pass {pass}: started");
        p.app.surface_window_click("N4", "strip2");
        assert_eq!((shown(&p, "knob1"), p.app.surface_picking_display.clone()), (Some("strip2".into()), None), "pass {pass}: on the zone clicked");
        assert!(std::fs::read_to_string(super::surface_screen::surface_file().unwrap()).unwrap_or_default().contains("in:T:display:N4:knob1:N4:strip2"), "pass {pass}: saved");
        // Clicked again on itself: stopped, the choice as it was.
        p.app.surface_window_click("N4", "knob1");
        p.app.surface_window_click("N4", "knob1");
        assert_eq!((shown(&p, "knob1"), p.app.surface_picking_display.clone()), (Some("strip2".into()), None), "pass {pass}: stopped");
        // A knob with nothing of its own starts nothing; a key opens its inverse to type, put on
        // as the list puts it, and taken off empty. A PTT key has none.
        p.app.surface_window_click("N4", "knob3");
        assert_eq!((p.app.surface_picking_display.clone(), p.app.surface_window.inverse.is_some()), (None, false), "pass {pass}: an empty knob");
        p.app.surface_window_click("N4", "key3");
        assert_eq!(p.app.surface_picking_display, None, "pass {pass}: a key chooses no screen");
        let mut edit = p.app.surface_window.inverse.take().expect("its inverse to type");
        edit.text = "MUTE".into();
        p.app.surface_set_inverse(edit);
        assert_eq!(p.app.surface_config.inverse_of("n4pro", "N4", "key3", Some("T")), Some("MUTE"), "pass {pass}");
        assert!(std::fs::read_to_string(super::surface_screen::surface_file().unwrap()).unwrap_or_default().contains("in:T:inverse:N4:key3:MUTE"), "pass {pass}: saved");
        p.app.surface_window_click("N4", "key3");
        let mut edit = p.app.surface_window.inverse.take().expect("again");
        assert_eq!(edit.text, "MUTE", "pass {pass}: with the text it has");
        edit.text.clear();
        p.app.surface_set_inverse(edit);
        assert_eq!(p.app.surface_config.inverse_of("n4pro", "N4", "key3", Some("T")), None, "pass {pass}: empty takes it off");
        p.app.surface_window_click("N4", "key4");
        assert!(p.app.surface_window.inverse.is_none(), "pass {pass}: a PTT has no inverse");
        // Its mapping gone while it is typed: the text goes with it.
        p.app.surface_window_click("N4", "key3");
        assert!(p.app.surface_window.inverse.is_some(), "pass {pass}: typing");
        assert!(p.app.surface_take_off("N4", "key3"), "pass {pass}");
        assert!(p.app.take_window_inverse().is_none(), "pass {pass}: gone with its mapping");
        assert!(p.app.surface_config.set_in(Some("T"), "n4pro", "N4", "key3", RadioFunction::AnfToggle));
        // Swiped two places on, the zone above knob1 is the place strip3: chosen there for knob5.
        p.input("N4", "swipe", InputValue::Relative(-44));
        let at = p.app.surface_place_of("N4", "knob3");
        assert_eq!(at, "knob5", "pass {pass}: knob3 is at the place knob5");
        p.app.surface_window_click("N4", "knob3");
        p.app.surface_window_click("N4", "strip1");
        assert_eq!(shown(&p, "knob5"), Some("strip3".into()), "pass {pass}: the place's zone");
        p.input("N4", "swipe", InputValue::Relative(88));
    }
}

/// A stop of a carousel dragged in the drawing goes where it was let go, as the section's arrows
/// move it, and the file is saved. Twice on one app.
#[test]
fn a_carousel_stop_dragged_goes_to_its_place() {
    let file = settings_file();
    let text = "carousel:n4pro:N4:knob0:on:A,B,C\nlayerkey:N4:key0:A\nlayerkey:N4:key1:B\nlayerkey:N4:key2:C\nin:A:keep:N4:key3\nin:B:keep:N4:key3\nin:C:keep:N4:key3\nready:A:N4\nready:B:N4\nready:C:N4\n";
    let mut p = Panel::new(&file, text);
    p.app.surface_modules.push(("N4".into(), Module::N4Pro, true));
    let panel = p.app.surface_panel("N4");
    p.app.surface_shown_panel = panel.clone();
    let order = |p: &Panel| p.app.surface_config.carousel_of("N4").map(|c| c.layers.join(","));
    for pass in 0..2 {
        p.app.surface_carousel_move("N4", 0, 2);
        assert_eq!(order(&p).as_deref(), Some("B,C,A"), "pass {pass}: the first to the last place");
        assert!(std::fs::read_to_string(super::surface_screen::surface_file().unwrap()).unwrap_or_default().contains(":B,C,A"), "pass {pass}: saved");
        p.app.surface_carousel_move("N4", 2, 0);
        assert_eq!(order(&p).as_deref(), Some("A,B,C"), "pass {pass}: and back");
        p.app.surface_carousel_move("N4", 1, 9);
        assert_eq!(order(&p).as_deref(), Some("A,B,C"), "pass {pass}: no such place, nothing moved");
        // Dragged out of the row: out of the carousel, saved; no such stop, nothing.
        p.app.surface_carousel_drop("N4", 1);
        assert_eq!(order(&p).as_deref(), Some("A,C"), "pass {pass}: out");
        assert!(std::fs::read_to_string(super::surface_screen::surface_file().unwrap()).unwrap_or_default().contains(":A,C"), "pass {pass}: saved");
        p.app.surface_carousel_drop("N4", 5);
        assert_eq!(order(&p).as_deref(), Some("A,C"), "pass {pass}: no such stop");
        p.app.surface_config = SurfaceConfig::parse(text).0;
    }
}

/// A function dropped on an N4 Pro's knob in the drawing goes on the place of the swipe list the
/// knob is at, as a turn of it does: after a swipe on the place shown there, back at the start on
/// the knob's own. Twice on one app.
#[test]
fn a_function_dropped_on_a_swiped_knob_goes_on_its_place() {
    let file = settings_file();
    let mut text = String::from("layerkey:N4:key0:L\nready:L:N4\n");
    for (n, f) in ["drive", "tx_gain", "nr_level", "vfo_a_volume", "rx2_nr_level", "master_volume"].iter().enumerate() {
        text += &format!("in:L:n4pro:N4:knob{n}:{f}\n");
    }
    let mut p = Panel::new(&file, &text);
    p.app.surface_modules.push(("N4".into(), Module::N4Pro, true));
    let panel = p.app.surface_panel("N4");
    p.app.surface_shown_panel = panel.clone();
    let at = |p: &Panel| p.app.surface_memory.swipe.get(&("N4".to_string(), Some("L".to_string()))).copied();
    let of = |p: &Panel, knob: &str| p.app.surface_config.function_of("n4pro", "N4", knob, Some("L"));
    for pass in 0..2 {
        p.app.surface_set_layer(&panel, Some("L".into()), "");
        p.frame();
        p.input("N4", "swipe", InputValue::Relative(-44));
        assert_eq!(at(&p), Some(2), "pass {pass}: two places on");
        assert_eq!(p.app.surface_place_of("N4", "knob0"), "knob2", "pass {pass}");
        assert!(p.app.surface_drop("N4", "knob0", RadioFunction::VfoATune), "pass {pass}: taken");
        assert_eq!(of(&p, "knob2"), Some(RadioFunction::VfoATune), "pass {pass}: on the place the knob is at");
        assert_eq!(of(&p, "knob0"), Some(RadioFunction::Drive), "pass {pass}: the knob's own place kept");
        p.input("N4", "swipe", InputValue::Relative(88));
        assert_eq!(at(&p), Some(0), "pass {pass}: back at the start");
        assert!(p.app.surface_drop("N4", "knob0", RadioFunction::MasterVolume), "pass {pass}");
        assert_eq!(of(&p, "knob0"), Some(RadioFunction::MasterVolume), "pass {pass}: on the knob's own");
        assert!(p.app.surface_drop("N4", "knob0", RadioFunction::Drive), "pass {pass}");
        assert!(p.app.surface_drop("N4", "knob2", RadioFunction::NrLevel), "pass {pass}");
        p.app.surface_set_layer(&panel, None, "");
    }
}

/// A function dragged onto a control in the drawing of the panels goes as learning puts it: the
/// same file as learning that control, in the layer that is on, a PTT held let go; refused with
/// learning's reason on a control of another kind, refused while a key is learned or a question
/// waits, and nothing on a control the module has not or a module not here. Twice, the second
/// drop on the same key taking the first's place.
#[test]
fn a_function_dropped_in_the_drawing_goes_as_learning_puts_it() {
    let file = settings_file();
    let text = "masterhub:P1:key3:ptt\nlayerkey:P1:key4:menu\nready:menu\n";
    let mut p = Panel::new(&file, text);
    let panel = p.app.surface_panel("P1");
    p.app.surface_shown_panel = panel.clone();
    for (pass, f) in [RadioFunction::AnfToggle, RadioFunction::NbToggle].into_iter().enumerate() {
        // What learning that function on key0 makes of the file.
        let before = p.app.surface_config.clone();
        p.app.surface_learn_action = f;
        p.app.surface_learning = true;
        p.app.surface_window.shown = true;
        p.input("P1", "key0", InputValue::Press(true));
        p.app.surface_window.shown = true;
        p.input("P1", "key0", InputValue::Press(false));
        let learned = std::mem::replace(&mut p.app.surface_config, before.clone());
        assert_eq!(learned.function_of("masterhub", "P1", "key0", None), Some(f), "pass {pass}: learned");
        // The PTT held, then the same function dropped there: the same file, and the PTT let go.
        p.input("P1", "key3", InputValue::Press(true));
        assert!(p.app.thetis_latches.surface, "pass {pass}: it transmits");
        assert!(p.app.surface_drop("P1", "key0", f), "pass {pass}: taken");
        assert_eq!(p.app.surface_config.to_text(), learned.to_text(), "pass {pass}: as learning puts it");
        assert!(!p.app.thetis_latches.surface, "pass {pass}: the PTT let go, as a learned key does");
        p.input("P1", "key3", InputValue::Press(false));
        // A turn on a key: refused with learning's reason, nothing changed.
        let now = p.app.surface_config.clone();
        assert!(!p.app.surface_drop("P1", "key1", RadioFunction::VfoATune), "pass {pass}");
        assert_eq!((&p.app.surface_config, p.app.surface_learn_note.clone()), (&now, rust_i18n::t!("screen_surface_wrong_kind").to_string()), "pass {pass}: a turn on a key");
        // A press-function on a knob's turn is refused too; on its press it goes.
        assert!(!p.app.surface_drop("K1", "knob0", f), "pass {pass}: a press on a turn");
        assert!(p.app.surface_drop("K1", "knobpress0", f), "pass {pass}: a press on a press");
        assert_eq!(p.app.surface_config.function_of("masterhub", "K1", "knobpress0", None), Some(f), "pass {pass}");
        // Not while a key is learned: it says why.
        let now = p.app.surface_config.clone();
        p.app.surface_learning = true;
        assert!(!p.app.surface_drop("P1", "key2", f), "pass {pass}: learning");
        assert_eq!((&p.app.surface_config, p.app.surface_learn_note.clone()), (&now, rust_i18n::t!("screen_drop_busy").to_string()), "pass {pass}");
        p.app.surface_learning = false;
        // Nothing on a control the module has not, nor on a module not here.
        assert!(!p.app.surface_drop("P1", "fader0", f) && !p.app.surface_drop("X9", "key0", f), "pass {pass}");
        assert_eq!(p.app.surface_config, now, "pass {pass}");
        // In the layer that is on.
        p.app.surface_set_layer(&panel, Some("menu".into()), "");
        assert!(p.app.surface_drop("P1", "key2", f), "pass {pass}: in menu");
        assert_eq!(p.app.surface_config.function_of("masterhub", "P1", "key2", Some("menu")), Some(f), "pass {pass}");
        assert_eq!(p.app.surface_config.function_of("masterhub", "P1", "key2", None), None, "pass {pass}: not in the base");
        // On the key on the way to the layer: refused as learning refuses it.
        let now = p.app.surface_config.clone();
        assert!(!p.app.surface_drop("P1", "key4", f), "pass {pass}: the layer's key");
        assert_eq!((&p.app.surface_config, p.app.surface_learn_note.clone()), (&now, rust_i18n::t!("screen_layer_on_the_way").to_string()), "pass {pass}");
        p.app.surface_set_layer(&panel, None, "");
        p.app.surface_learn_note.clear();
    }
    // A question waiting for its answer: no drop until it is answered.
    p.app.surface_cut_ask = Some(CutAsk { cut: WindowCut::RemoveLayer("menu".into()), panel: panel.clone(), before: p.app.surface_config.clone(), stranded: Vec::new(), removed: Vec::new(), by_wizard: false });
    let now = p.app.surface_config.clone();
    assert!(!p.app.surface_can_drop() && !p.app.surface_drop("P1", "key2", RadioFunction::AnfToggle));
    assert_eq!(p.app.surface_config, now);
}

/// A module of the base that comes is given its place, or why it has none, and loses it when it goes;
/// the base coming again works it out again; a panel of its own gets none. Here no MasterHub of these
/// serials is on the computer, so each says it has no ports; a new session keeps that. Twice.
#[test]
fn a_module_of_the_base_is_placed_when_it_comes_and_forgotten_when_it_goes() {
    use sdr_remote_surface::base_place::NoPlace;
    let file = crate::ui::radio_function_record::settings_file();
    let mut p = Panel::new(&file, "");
    for pass in 0..2 {
        let (base, knob) = (format!("TESTBASE{pass}"), format!("TESTKNOB{pass}"));
        p.events.send(SurfaceEvent::Appeared { serial: knob.clone(), module: Module::Knob, software_ok: true }).unwrap();
        p.frame();
        assert_eq!(p.app.surface_memory.base_spots.get(&knob), Some(&Err(NoPlace::NoBase)), "pass {pass}: no base yet");
        p.events.send(SurfaceEvent::Appeared { serial: base.clone(), module: Module::Base, software_ok: true }).unwrap();
        p.frame();
        assert_eq!(p.app.surface_memory.base_spots.get(&knob), Some(&Err(NoPlace::NoPorts)), "pass {pass}: the base came");
        sdr_remote_logic::panel_frame::new_session(&mut p.app);
        assert_eq!(p.app.surface_memory.base_spots.get(&knob), Some(&Err(NoPlace::NoPorts)), "pass {pass}: a new session keeps it");
        assert!(!p.app.surface_memory.base_spots.contains_key(&base), "pass {pass}: the base itself lies nowhere");
        p.events.send(SurfaceEvent::Appeared { serial: format!("S{pass}"), module: Module::StreonorS6, software_ok: true }).unwrap();
        p.frame();
        assert!(!p.app.surface_memory.base_spots.contains_key(&format!("S{pass}")), "pass {pass}: a panel of its own");
        p.events.send(SurfaceEvent::Gone { serial: knob.clone() }).unwrap();
        p.frame();
        assert!(!p.app.surface_memory.base_spots.contains_key(&knob), "pass {pass}: gone, its place too");
        p.events.send(SurfaceEvent::Gone { serial: base.clone() }).unwrap();
        p.frame();
        assert_eq!(p.app.surface_memory.base_spots.get("K1"), Some(&Err(NoPlace::NoBase)), "pass {pass}: the base gone, the others have none");
    }
}

/// The settings of every panel with a module, one after the other, as the drawing of each shows its own.
fn settings_of_every_panel(app: &mut crate::ui::SdrRemoteApp, ui: &mut egui::Ui) {
    let mut panels: Vec<String> = app.surface_modules.iter().map(|m| app.surface_panel(&m.0)).collect();
    panels.sort();
    panels.dedup();
    for panel in panels {
        app.render_surface_settings(ui, &panel);
    }
}

/// A click on the button showing `text` in the settings of the panels, drawn on the tab: drawn
/// once to find it, then the press and the release, as a hand does.
fn click_in_settings(p: &mut Panel, text: &str) {
    let ctx = egui::Context::default();
    let screen = Some(egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1200.0, 900.0)));
    let mut at = None;
    for events in [Vec::new(), Vec::new(), vec!["press"], vec!["release"]] {
        let events = events
            .into_iter()
            .filter_map(|e| at.map(|pos| (e, pos)))
            .flat_map(|(e, pos)| {
                let button = egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: e == "press", modifiers: Default::default() };
                [egui::Event::PointerMoved(pos), button]
            })
            .collect();
        let out = ctx.run(egui::RawInput { screen_rect: screen, events, ..Default::default() }, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| settings_of_every_panel(&mut p.app, ui));
        });
        let found = out.shapes.iter().find_map(|c| match &c.shape {
            egui::Shape::Text(t) if t.galley.text() == text => Some(t.visual_bounding_rect().center()),
            _ => None,
        });
        at = at.or(found);
        assert!(at.is_some(), "{text} drawn");
    }
}

/// Whether the first button showing `text` in the settings of the panels, drawn on the tab, is
/// lit: the blue fill of a choice that stands.
fn lit_in_settings(p: &mut Panel, text: &str) -> bool {
    let ctx = egui::Context::default();
    let screen = Some(egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1200.0, 900.0)));
    let out = ctx.run(egui::RawInput { screen_rect: screen, ..Default::default() }, |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| settings_of_every_panel(&mut p.app, ui));
    });
    let at = out.shapes.iter().find_map(|c| match &c.shape {
        egui::Shape::Text(t) if t.galley.text() == text => Some(t.visual_bounding_rect().center()),
        _ => None,
    });
    let at = at.unwrap_or_else(|| panic!("{text} drawn"));
    out.shapes.iter().any(|c| matches!(&c.shape, egui::Shape::Rect(r) if r.rect.contains(at) && r.fill == egui::Color32::from_rgb(100, 160, 230)))
}

/// Clicks the first button showing `text` that `draw` draws, as a user does: drawn, pointed at,
/// pressed and let go, a frame each. Whether it was drawn.
fn click_drawn(p: &mut Panel, text: &str, mut draw: impl FnMut(&mut super::SdrRemoteApp, &mut egui::Ui)) -> bool {
    let ctx = egui::Context::default();
    let screen = Some(egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1600.0, 1200.0)));
    let mut at = None;
    for events in [Vec::new(), Vec::new(), vec!["press"], vec!["release"]] {
        let events = events
            .into_iter()
            .filter_map(|e| at.map(|pos| (e, pos)))
            .flat_map(|(e, pos)| {
                let button = egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: e == "press", modifiers: Default::default() };
                [egui::Event::PointerMoved(pos), button]
            })
            .collect();
        let out = ctx.run(egui::RawInput { screen_rect: screen, events, ..Default::default() }, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| draw(&mut p.app, ui));
        });
        let found = out.shapes.iter().find_map(|c| match &c.shape {
            egui::Shape::Text(t) if t.galley.text() == text => Some(t.visual_bounding_rect().center()),
            _ => None,
        });
        at = at.or(found);
        if at.is_none() {
            return false;
        }
    }
    true
}

/// While a carousel's key is chosen, neither button that removes the layer that is on does anything
/// (it would take the layer the choice is about); free again, the first asks and the second removes.
/// Twice, and the removing once after both passes (the layer is gone then).
#[test]
fn removing_the_layer_waits_while_a_carousel_s_key_is_chosen() {
    let file = settings_file();
    let mut p = Panel::new(&file, "carousel:masterhub:K1:knob0:off:A\nmasterhub:P1:key0:ptt\nready:A\n");
    let panel = p.app.surface_panel("P1");
    p.app.surface_shown_panel = panel.clone();
    let remove = rust_i18n::t!("screen_layer_remove").to_string();
    let yes = rust_i18n::t!("screen_layer_remove_yes").to_string();
    let draw = |app: &mut super::SdrRemoteApp, ui: &mut egui::Ui| {
        let (shown, layer) = (app.surface_shown_panel.clone(), app.surface_layers.get(&app.surface_shown_panel).cloned());
        app.render_layer_setup(ui, &shown, &layer)
    };
    for pass in 0..2 {
        p.app.surface_layers.insert(panel.clone(), "A".into());
        p.app.surface_picking_carousel = Some(("K1".to_string(), super::surface_screen::CarouselPick::Show));
        assert!(click_drawn(&mut p, &remove, draw), "pass {pass}: drawn");
        assert!(p.app.surface_remove_ask.is_none(), "pass {pass}: not asked while choosing");
        p.app.surface_remove_ask = Some("A".into());
        assert!(click_drawn(&mut p, &yes, draw), "pass {pass}: yes drawn");
        assert!(p.app.surface_config.layers().contains(&"A".to_string()), "pass {pass}: not removed while choosing");
        assert_eq!(p.app.surface_remove_ask.as_deref(), Some("A"), "pass {pass}: the button did nothing, the question stays");
        p.app.surface_picking_carousel = None;
        p.app.surface_remove_ask = None;
        assert!(click_drawn(&mut p, &remove, draw), "pass {pass}: drawn, free");
        assert_eq!(p.app.surface_remove_ask.as_deref(), Some("A"), "pass {pass}: free, it asks");
        p.app.surface_remove_ask = None;
    }
    // After both passes, so nothing has to be put back: free, the yes removes the layer.
    p.app.surface_remove_ask = Some("A".into());
    assert!(click_drawn(&mut p, &yes, draw), "yes drawn, free");
    assert!(!p.app.surface_config.layers().contains(&"A".to_string()), "free, the yes removes the layer");
}

/// The button on the MIDI tab is the one way to the panel window: drawn on the tab, a click opens
/// it and a second closes it. Twice.
#[test]
fn the_tab_s_button_opens_and_closes_the_panel_window() {
    let file = settings_file();
    let mut p = Panel::new(&file, "masterhub:P1:key0:ptt\n");
    let button = rust_i18n::t!("screen_panel_window").to_string();
    for pass in 0..2 {
        assert!(!p.app.surface_window_open, "pass {pass}: closed");
        assert!(click_drawn(&mut p, &button, |app, ui| app.render_surface_section(ui)), "pass {pass}: the button drawn");
        assert!(p.app.surface_window_open, "pass {pass}: opened");
        assert!(click_drawn(&mut p, &button, |app, ui| app.render_surface_section(ui)), "pass {pass}: drawn again");
        assert!(!p.app.surface_window_open, "pass {pass}: closed again");
    }
}

/// "Learn on a new place" of a panel with an N4 Pro starts learning the function on a new place of
/// the list, and lets go of a panel PTT held, as Learn does (where it lands:
/// `a_new_place_is_learned_after_the_last_and_takes_only_a_function`). Twice.
#[test]
fn learn_on_a_new_place_lets_the_ptt_go() {
    let file = settings_file();
    let mut p = Panel::new(&file, "n4pro:N4:key4:ptt\n");
    p.app.surface_modules.push(("N4".into(), Module::N4Pro, true));
    p.app.surface_shown_panel = p.app.surface_panel("N4");
    let new_place = rust_i18n::t!("screen_learn_new_place").to_string();
    for pass in 0..2 {
        p.input("N4", "key4", InputValue::Press(true));
        assert!(p.app.tx_latches(0).0.surface, "pass {pass}: held");
        assert!(click_drawn(&mut p, &new_place, |app, ui| app.render_learn_on_the_panel(ui)), "pass {pass}: the button");
        assert!(p.app.surface_learning && p.app.surface_learn_new_place, "pass {pass}: learning a new place");
        assert!(!p.app.tx_latches(0).0.surface, "pass {pass}: the PTT let go");
        p.app.surface_window.shown = true;
        p.input("N4", "key4", InputValue::Press(false));
        assert!(click_drawn(&mut p, &rust_i18n::t!("screen_cancel"), |app, ui| app.render_learn_on_the_panel(ui)), "pass {pass}: Cancel");
        assert!(!p.app.surface_learning && !p.app.surface_learn_new_place, "pass {pass}: ended");
    }
}

/// The group wizard keeps what the tab's own group learning kept: a group of another panel is not
/// taken by its name, a control of another panel is no member's knob or screen (a turn, a knob, a
/// press), and the name of an
/// existing group of this panel brings its members along, so Done keeps them, with one added. Twice.
#[test]
fn the_group_wizard_keeps_a_group_to_its_panel_and_its_members() {
    let file = settings_file();
    let mut p = Panel::new(&file, "group:Vol:P1:key1\nmember:Vol:K1:knob0:P1:key5:rx1_volume\n");
    p.app.surface_modules.push(("N4".into(), Module::N4Pro, true));
    let (hub, n4) = (p.app.surface_panel("P1"), p.app.surface_panel("N4"));
    assert_ne!(hub, n4, "two panels");
    let path = super::surface_screen::surface_file().unwrap();
    // On disk before: what Done did not write is not in it.
    p.app.save_surface_config();
    let other = rust_i18n::t!("screen_other_panel").to_string();
    let note = |p: &Panel| p.app.surface_group_wizard.as_ref().map(|w| w.note.clone()).unwrap_or_default();
    let feed = |p: &mut Panel, serial: &str, control: &str, value: InputValue| {
        p.app.surface_window.shown = true;
        p.input(serial, control, value);
    };
    p.app.surface_learn_action = RadioFunction::TxGain;
    for pass in 0..2 {
        // On the N4's panel the hub's group is not taken by its name.
        p.app.surface_shown_panel = n4.clone();
        p.app.surface_group_wizard_start(None, false);
        p.app.surface_group_wizard.as_mut().expect("runs").name = "Vol".into();
        p.app.surface_group_wizard_next();
        let w = p.app.surface_group_wizard.clone().expect("still runs");
        assert_eq!((w.step, note(&p)), (super::surface_screen::group_wizard::GroupStep::Name, other.clone()), "pass {pass}: another panel's group");
        p.app.surface_group_wizard_cancel("test");
        // On its own panel: its key and its members come along.
        p.app.surface_shown_panel = hub.clone();
        p.app.surface_group_wizard_start(None, false);
        p.app.surface_group_wizard.as_mut().expect("runs").name = "Vol".into();
        p.app.surface_group_wizard_next();
        let w = p.app.surface_group_wizard.clone().expect("runs");
        assert_eq!((w.key.clone(), w.members.len()), (Some(("P1".into(), "key1".into())), 1 + pass), "pass {pass}: its key and its members");
        p.app.surface_group_wizard_next();
        // A turn on the other panel is no member's knob.
        feed(&mut p, "N4", "knob1", InputValue::Relative(1));
        assert_eq!((note(&p), p.app.surface_group_wizard.as_ref().unwrap().knob.clone()), (other.clone(), None), "pass {pass}: another panel's knob");
        // A knob of the other panel, as the wizard would have it, with a screen here: refused.
        p.app.surface_group_wizard.as_mut().unwrap().knob = Some(("N4".into(), "knob1".into()));
        p.app.surface_group_wizard.as_mut().unwrap().note.clear();
        feed(&mut p, "P1", "key6", InputValue::Press(true));
        assert_eq!((note(&p), p.app.surface_group_wizard.as_ref().unwrap().members.len()), (other.clone(), 1 + pass), "pass {pass}: a knob of another panel");
        p.app.surface_group_wizard.as_mut().unwrap().knob = None;
        // A member more on this panel each pass, so the file shows what Done wrote.
        feed(&mut p, "K1", &format!("knob{}", 1 + pass), InputValue::Relative(1));
        // With the knob here, a screen of the other panel: refused, as the turn there was.
        assert!(sdr_remote_logic::panel_input::screen_of(Module::N4Pro, "key2").is_some(), "a screen there");
        p.app.surface_group_wizard.as_mut().unwrap().note.clear();
        feed(&mut p, "N4", "key2", InputValue::Press(true));
        assert_eq!((note(&p), p.app.surface_group_wizard.as_ref().unwrap().members.len()), (other.clone(), 1 + pass), "pass {pass}: a screen of another panel");
        feed(&mut p, "P1", &format!("key{}", 7 + pass), InputValue::Press(true));
        assert_eq!(p.app.surface_group_wizard.as_ref().unwrap().members.len(), 2 + pass, "pass {pass}: a member added");
        p.app.surface_group_wizard_next();
        p.app.surface_window.shown = true;
        p.app.surface_group_wizard_done();
        let (read, _) = SurfaceConfig::parse(&std::fs::read_to_string(&path).unwrap());
        let g = read.groups.iter().find(|g| g.name == "Vol").expect("still there");
        let m: Vec<_> = g.members.iter().map(|m| (m.knob_module.as_str(), m.knob.as_str(), m.screen_module.as_str(), m.screen.as_str(), m.function)).collect();
        let mut want = vec![("K1", "knob0", "P1", "key5", RadioFunction::VfoAVolume), ("K1", "knob1", "P1", "key7", RadioFunction::TxGain)];
        if pass == 1 {
            want.push(("K1", "knob2", "P1", "key8", RadioFunction::TxGain));
        }
        assert_eq!(m, want, "pass {pass}: Done kept its members as they were, and wrote the new one");
    }
}

/// Member + opens the group wizard at its members, and Done with none added: the file keeps the group's
/// members as they were, on the same knob and screen modules (the one path that passes the members once).
/// Twice.
#[test]
fn done_with_no_member_added_keeps_the_members_as_they_were() {
    let file = settings_file();
    let mut p = Panel::new(&file, "group:Vol:P1:key1\nmember:Vol:K1:knob0:P1:key5:rx1_volume\n");
    p.app.surface_shown_panel = p.app.surface_panel("P1");
    let path = super::surface_screen::surface_file().unwrap();
    for pass in 0..2 {
        p.app.surface_group_wizard_start(Some("Vol".into()), true);
        let w = p.app.surface_group_wizard.clone().expect("runs");
        assert_eq!(w.members.len(), 1, "pass {pass}: at its members");
        p.app.surface_group_wizard_next();
        p.app.surface_window.shown = true;
        p.app.surface_group_wizard_done();
        assert!(p.app.surface_group_wizard.is_none(), "pass {pass}: done");
        let (read, _) = SurfaceConfig::parse(&std::fs::read_to_string(&path).unwrap());
        let g = read.groups.iter().find(|g| g.name == "Vol").expect("still there");
        let m: Vec<_> = g.members.iter().map(|m| (m.knob_module.as_str(), m.knob.as_str(), m.screen_module.as_str(), m.screen.as_str(), m.function)).collect();
        assert_eq!(m, vec![("K1", "knob0", "P1", "key5", RadioFunction::VfoAVolume)], "pass {pass}: as they were");
    }
}

/// One thing waits for a press at a time: Learn stops a carousel's key being chosen, and choosing one
/// stops Learn, a place being made new and a screen being chosen. While a question about a change is
/// open nothing starts to wait (not Learn, not a screen's choice, not a carousel's key), and the note
/// says why. Twice. Each of
/// the seven places that make something wait does so only after `surface_start_waiting` said yes: read
/// from the code (a layer, swap or back key starts from a press in the drawing).
#[test]
fn one_waits_for_a_press_at_a_time_and_none_while_a_question_is_open() {
    let file = settings_file();
    let mut p = Panel::new(&file, "masterhub:P1:key0:ptt\nmasterhub:P1:key1:anf_toggle\n");
    let panel = p.app.surface_panel("P1");
    p.app.surface_shown_panel = panel.clone();
    assert!(p.app.surface_config.set_carousel("masterhub", "K1", "knob0", &["A".to_string(), "B".to_string()]));
    let learn = rust_i18n::t!("screen_learn").to_string();
    let choose = rust_i18n::t!("screen_carousel_choose_key").to_string();
    for pass in 0..2 {
        // Choosing a carousel's key, then Learn: the choice stops.
        assert!(click_drawn(&mut p, &choose, |app, ui| app.render_carousel_setup(ui, &panel, &[])), "pass {pass}: choose drawn");
        assert!(p.app.surface_picking_carousel.is_some() && !p.app.surface_learning, "pass {pass}: choosing");
        assert!(click_drawn(&mut p, &learn, |app, ui| app.render_learn_on_the_panel(ui)), "pass {pass}: Learn drawn");
        assert!(p.app.surface_learning && p.app.surface_picking_carousel.is_none(), "pass {pass}: Learn stopped the choice");
        // Learning on a new place, then choosing a carousel's key: Learn stops, the new place with it.
        p.app.surface_learn_new_place = true;
        assert!(click_drawn(&mut p, &choose, |app, ui| app.render_carousel_setup(ui, &panel, &[])), "pass {pass}: choose drawn while learning");
        assert!(p.app.surface_picking_carousel.is_some() && !p.app.surface_learning, "pass {pass}: the choice stopped Learn");
        assert!(!p.app.surface_learn_new_place, "pass {pass}: and the new place");
        // A screen being chosen, then a carousel's key: the screen's choice stops.
        p.app.surface_picking_carousel = None;
        p.app.surface_start_picking_display(0);
        assert!(p.app.surface_picking_display.is_some(), "pass {pass}: a screen being chosen");
        assert!(click_drawn(&mut p, &choose, |app, ui| app.render_carousel_setup(ui, &panel, &[])), "pass {pass}: choose drawn while a screen is chosen");
        assert!(p.app.surface_picking_display.is_none() && p.app.surface_picking_carousel.is_some(), "pass {pass}: the carousel's key stopped it");
        p.app.surface_picking_carousel = None;
        // A question open: nothing starts.
        p.app.surface_cut_ask = Some(CutAsk { cut: WindowCut::RemoveLayer("menu".into()), panel: panel.clone(), before: p.app.surface_config.clone(), stranded: Vec::new(), removed: Vec::new(), by_wizard: false });
        click_drawn(&mut p, &learn, |app, ui| app.render_learn_on_the_panel(ui));
        assert!(!p.app.surface_learning, "pass {pass}: no Learn under a question");
        click_drawn(&mut p, &choose, |app, ui| app.render_carousel_setup(ui, &panel, &[]));
        assert!(p.app.surface_picking_carousel.is_none(), "pass {pass}: no carousel key under a question");
        p.app.surface_start_picking_display(0);
        assert!(p.app.surface_picking_display.is_none(), "pass {pass}: no screen choice under a question");
        assert_eq!(p.app.surface_learn_note, rust_i18n::t!("screen_drop_busy").to_string(), "pass {pass}: and the note says why");
        p.app.surface_cut_answer(CutAnswer::Cancel);
        assert!(p.app.surface_learn_note.is_empty(), "pass {pass}: answered, the note goes");
        p.app.surface_cut_ask = Some(CutAsk { cut: WindowCut::RemoveLayer("menu".into()), panel: panel.clone(), before: p.app.surface_config.clone(), stranded: Vec::new(), removed: Vec::new(), by_wizard: false });
        p.app.surface_learn_note = "another note".into();
        p.app.surface_cut_answer(CutAnswer::Cancel);
        assert_eq!(p.app.surface_learn_note, "another note", "pass {pass}: only the note of the refusal goes");
        p.app.surface_learn_note.clear();
        p.app.surface_start_picking_display(0);
        assert!(p.app.surface_picking_display.is_some(), "pass {pass}: free again");
        p.app.surface_picking_display = None;
    }
    // Every file of the window, without comments (so a comment line in between does not count).
    let setters = ["self.surface_learning = true", "self.surface_learning_layer_key = Some(", "self.surface_learning_back = Some(", "self.surface_picking_display = Some(", "self.surface_picking_carousel = Some("];
    let (mut found, mut asks) = (0, 0);
    for src in [include_str!("surface_screen.rs"), include_str!("surface_screen/window.rs"), include_str!("surface_screen/wizard.rs"), include_str!("surface_screen/group_wizard.rs")] {
        let code = sdr_remote_core::source_text::without_line_comments(&sdr_remote_core::source_text::production_code(src));
        let lines: Vec<&str> = code.lines().filter(|l| !l.trim().is_empty()).collect();
        for (i, line) in lines.iter().enumerate() {
            if setters.iter().any(|s| line.contains(s)) {
                found += 1;
                // Its answer used: in an `if`, after `&&` or in a `filter`, not a call on its own line.
                assert!(lines[i.saturating_sub(2)..i].iter().any(|l| l.contains("self.surface_start_waiting(") && !l.trim_start().starts_with("self.surface_start_waiting(")), "{line:?}: only after surface_start_waiting said yes");
            }
        }
        asks += code.matches("self.surface_start_waiting(").count();
    }
    assert_eq!(found, 7, "the seven places that make something wait");
    assert_eq!(asks, 7, "and one ask for each");
}

/// Learning on the panel itself, in the drawing: Learn starts it and lets go of a panel PTT held,
/// and the row waits while anything else waits (a layer key or a way back being learned, a screen
/// being chosen, a layer being set up, the group wizard). Without a panel module Learn does nothing; while it
/// learns Cancel and Escape end it. A group's Member + in the assignments opens the group wizard at
/// its members. Twice.
#[test]
fn learn_in_the_drawing_lets_the_ptt_go_and_waits_while_another_learns() {
    use super::surface_screen::LearningKey;
    let file = settings_file();
    let mut p = Panel::new(&file, "masterhub:P1:key0:ptt\ngroup:Vol:P1:key1\nmember:Vol:K1:knob0:P1:key5:rx1_volume\nlayerkey:P1:key2:S\nin:S:keep:P1:key3\n");
    let panel = p.app.surface_panel("P1");
    p.app.surface_shown_panel = panel.clone();
    assert!(!p.app.surface_config.is_ready(Some("S"), &|m| m == "P1"), "S is being set up");
    let learn = rust_i18n::t!("screen_learn").to_string();
    let escape = |p: &mut Panel| {
        let key = egui::Event::Key { key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() };
        let _ = egui::Context::default().run(egui::RawInput { events: vec![key], ..Default::default() }, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| p.app.render_learn_on_the_panel(ui));
        });
    };
    let member = rust_i18n::t!("screen_member_add").to_string();
    for pass in 0..2 {
        // Something else waiting: no row to start it from.
        for busy in ["layer key", "way back", "screen", "layer set up", "wizard"] {
            // Free before each: a stand refused does not pass by the one before it.
            assert!(!p.app.surface_window_busy(), "pass {pass}: free before the {busy}");
            match busy {
                "layer key" => p.app.surface_learning_layer_key = Some(LearningKey::Layer("X".into())),
                "way back" => p.app.surface_learning_back = Some("S".into()),
                "screen" => p.app.surface_picking_display = Some((None, "P1".into(), "key1".into())),
                "layer set up" => p.app.surface_set_layer(&panel, Some("S".into()), ""),
                _ => p.app.surface_group_wizard_start(None, false),
            }
            assert!(!click_drawn(&mut p, &learn, |app, ui| app.render_learn_on_the_panel(ui)), "pass {pass}: not while a {busy} waits");
            assert!(!p.app.surface_learning, "pass {pass}, {busy}");
            p.app.surface_learning_layer_key = None;
            p.app.surface_learning_back = None;
            p.app.surface_picking_display = None;
            p.app.surface_set_layer(&panel, None, "");
            if p.app.surface_group_wizard.is_some() {
                p.app.surface_group_wizard_cancel("test");
            }
        }
        // No module of a panel: Learn drawn but does nothing.
        let modules = std::mem::take(&mut p.app.surface_modules);
        assert!(click_drawn(&mut p, &learn, |app, ui| app.render_learn_on_the_panel(ui)), "pass {pass}: drawn without a module");
        assert!(!p.app.surface_learning, "pass {pass}: but off");
        p.app.surface_modules = modules;
        // Free: Learn starts it, and a held PTT goes.
        p.input("P1", "key0", InputValue::Press(true));
        assert!(p.app.tx_latches(0).0.surface, "pass {pass}: held");
        assert!(click_drawn(&mut p, &learn, |app, ui| app.render_learn_on_the_panel(ui)), "pass {pass}: the row");
        assert!(p.app.surface_learning && !p.app.surface_learn_new_place, "pass {pass}: learning");
        assert!(!p.app.tx_latches(0).0.surface, "pass {pass}: the PTT let go");
        // The drawing drawn, as learning needs.
        p.app.surface_window.shown = true;
        p.input("P1", "key0", InputValue::Press(false));
        assert!(p.app.surface_learning, "pass {pass}: the release learned nothing");
        // Learning: no second start, only what it learns and Cancel.
        assert!(!click_drawn(&mut p, &learn, |app, ui| app.render_learn_on_the_panel(ui)), "pass {pass}: no Learn while learning");
        assert!(click_drawn(&mut p, &rust_i18n::t!("screen_cancel"), |app, ui| app.render_learn_on_the_panel(ui)), "pass {pass}: Cancel");
        assert!(!p.app.surface_learning, "pass {pass}: cancelled");
        // And again, ended by Escape.
        assert!(click_drawn(&mut p, &learn, |app, ui| app.render_learn_on_the_panel(ui)), "pass {pass}: learning again");
        assert!(p.app.surface_learning, "pass {pass}");
        escape(&mut p);
        assert!(!p.app.surface_learning, "pass {pass}: Escape ends it");
        // Member + of the group: its wizard, at its members.
        let panel = p.app.surface_shown_panel.clone();
        assert!(click_drawn(&mut p, &member, |app, ui| app.render_mapping_blocks(ui, &panel, &[None])), "pass {pass}: Member + drawn");
        let w = p.app.surface_group_wizard.clone().expect("the wizard");
        assert_eq!((w.name.as_str(), w.step), ("Vol", super::surface_screen::group_wizard::GroupStep::Members), "pass {pass}");
        p.app.surface_group_wizard_cancel("test");
    }
}

/// A panel PTT held lets go when the PTT mode is changed by its buttons in the settings (on the
/// tab and in the panel window alike, one block), and each button sets its own mode. Twice.
#[test]
fn changing_the_ptt_mode_by_its_buttons_lets_the_panel_ptt_go() {
    let file = settings_file();
    let mut p = Panel::new(&file, "masterhub:P1:key0:ptt\n");
    let (toggle, push) = (rust_i18n::t!("screen_toggle").to_string(), rust_i18n::t!("screen_push_to_talk").to_string());
    for pass in 0..2 {
        for (button, want) in [(&toggle, true), (&push, false)] {
            p.input("P1", "key0", InputValue::Press(true));
            assert!(p.app.tx_latches(0).0.surface, "pass {pass}: held before {button}");
            click_in_settings(&mut p, button);
            assert_eq!(p.app.surface_config.ptt_toggle, want, "pass {pass}: {button} sets its mode");
            assert!(!p.app.tx_latches(0).0.surface, "pass {pass}: {button} lets the PTT go");
            p.input("P1", "key0", InputValue::Press(false));
            assert!(!p.app.tx_latches(0).0.surface, "pass {pass}: the key let go after {button}");
        }
    }
}

/// The name a picture is put under (`picture_name_of`) is the name the panel shows it by: with
/// only that picture in the folder, the key shows it - a function's, a layer key's, a group key's,
/// a swap key's page that is on (its first, and its second while that is on), a key's own text over
/// its function while that is off, and a function's own on a key with a text of its own whose
/// function has no on and off (that text is never shown). And with every other name the key shows
/// none of it. Twice.
#[test]
fn a_picture_is_put_under_the_name_the_panel_shows_it_by() {
    let file = settings_file();
    let mut p = Panel::new(
        &file,
        "masterhub:P1:key0:rx1_audio\nlayerkey:P1:key1:RX1-extra\ngroup:Contest:P1:key2\nmasterhub:P1:key3:rx1_audio\ninverse:P1:key3:Mute\nswapkey:P1:key4:Day:Night\nmasterhub:P1:key5:band_up\ninverse:P1:key5:Up\n",
    );
    p.app.rx1_enabled = false;
    let device = sdr_remote_surface::masterhub::DEVICE.to_string();
    let layer_of = |p: &Panel| p.app.surface_layers.get(sdr_remote_surface::masterhub::DEVICE).cloned();
    let name_of = |p: &Panel, key: &str| {
        let is_switch = |f| p.app.is_switch(f);
        sdr_remote_logic::panel_look::picture_name_of(&p.app.surface_config, "masterhub", "P1", key, layer_of(p).as_deref(), &is_switch).expect("a picture of its own")
    };
    let keys = [("key0", 0u8), ("key1", 1), ("key2", 2), ("key3", 3), ("key5", 5), ("key4", 4)];
    for (pass, page) in [(0, None), (1, Some("Night")), (2, None), (3, Some("Night"))] {
        match page {
            Some(l) => p.app.surface_layers.insert(device.clone(), l.to_string()),
            None => p.app.surface_layers.remove(&device),
        };
        // On its page Night the swap key stays what it is; the other keys are of the base only.
        let keys = if page.is_some() { &keys[5..] } else { &keys[..] };
        let names: Vec<String> = keys.iter().map(|(key, _)| name_of(&p, key)).collect();
        let want: &[&str] = if page.is_some() { &["night"] } else { &["rx1_audio", "rx1-extra", "contest", "mute", "band_up", "day"] };
        assert_eq!(names, want, "pass {pass}");
        for ((key, screen), name) in keys.iter().zip(&names) {
            let shown = |c: &ScreenContent| if *key == "key3" { c.overlay.is_some() } else { c.icon.is_some() };
            p.app.surface_icons.set_for_test(vec![name.clone()]);
            assert!(shown(&p.screen("P1", *screen)), "pass {pass}: {key} shows {name}.png");
            let others: Vec<String> = names.iter().filter(|n| *n != name).cloned().collect();
            p.app.surface_icons.set_for_test(others);
            assert!(!shown(&p.screen("P1", *screen)), "pass {pass}: {key} shows no other");
        }
    }
}

/// A picture is put only on a control whose picture a screen draws (`picture_is_shown`): a key and
/// the dial, a knob shown on a key, and a knob's press with its own text over that key; not a knob
/// shown nowhere, not its press, and not the press of a shown knob without a text of its own (its
/// function is never drawn). And with only that picture in the folder, a screen shows it exactly
/// where the rule says one does. Twice.
#[test]
fn a_picture_is_put_only_where_a_screen_shows_it() {
    use sdr_remote_logic::panel_output::every_screen;
    let file = settings_file();
    let mut p = Panel::new(
        &file,
        "option:layered_displays:1\nmasterhub:P1:key0:band_up\nmasterhub:D1:dial:drive\n\
         masterhub:K1:knob0:nr_level\nmasterhub:K1:knobpress0:rx1_audio\ninverse:K1:knobpress0:Mute0\n\
         masterhub:K1:knob1:vfo_a_volume\ndisplay:K1:knob1:P1:key6\nmasterhub:K1:knobpress1:rx1_audio\ninverse:K1:knobpress1:Mute1\n\
         masterhub:K1:knob2:rx2_nr_level\ndisplay:K1:knob2:P1:key7\nmasterhub:K1:knobpress2:rx1_audio\n",
    );
    p.app.rx1_enabled = false;
    let controls = [("P1", "key0", true), ("D1", "dial", true), ("K1", "knob0", false), ("K1", "knobpress0", false), ("K1", "knob1", true), ("K1", "knobpress1", true), ("K1", "knobpress2", false)];
    let screens: Vec<(&str, u8)> = [("P1", Module::Keypad), ("D1", Module::Dial)].iter().flat_map(|(serial, kind)| every_screen(*kind).into_iter().map(move |(i, _)| (*serial, i))).collect();
    for pass in 0..2 {
        for (serial, control, shown) in controls {
            let kind = p.app.surface_modules.iter().find(|m| m.0 == serial).map(|m| m.1).expect("a module");
            let is_switch = |f| p.app.is_switch(f);
            let rule = sdr_remote_logic::panel_look::picture_is_shown(&p.app.surface_config, "masterhub", kind, serial, control, None, &p.app.surface_groups_on, &is_switch);
            assert_eq!(rule, shown, "pass {pass}: {serial} {control} by the rule");
            let name = sdr_remote_logic::panel_look::picture_name_of(&p.app.surface_config, "masterhub", serial, control, None, &is_switch).expect("a picture of its own");
            p.app.surface_icons.set_for_test(vec![name.clone()]);
            let drawn = screens.iter().any(|(s, i)| {
                let c = p.screen(s, *i);
                c.icon.is_some() || c.overlay.is_some()
            });
            assert_eq!(drawn, shown, "pass {pass}: {serial} {control} ({name}.png) on a screen");
        }
        p.app.surface_icons.set_for_test(Vec::new());
        // In the window: a click with a picture waiting puts it only where the rule says.
        for (serial, control, shown) in controls {
            let ui = &mut p.app;
            ui.surface_window.picture = Some(super::surface_screen::window::DroppedPicture { name: "a.png".into(), png: Vec::new(), replace: None });
            ui.surface_window.picture_note.clear();
            ui.surface_window_click(serial, control);
            let refused = rust_i18n::t!("screen_window_picture_no_screen").to_string();
            assert_eq!(ui.surface_window.picture_note == refused, !shown, "pass {pass}: {serial} {control} in the window");
            ui.surface_window.picture = None;
        }
    }
}

/// A panel's waterfall gets the full-band row of its receiver's DDC, as the desktop's: RX1 and
/// VRX1 RX1's, RX2 and VRX2 RX2's, and only while it is of now - not switched off, not one that
/// stopped coming, not before one came, not one of the session before on a link that stayed up.
/// Twice.
#[test]
fn a_panel_gets_the_full_band_row_of_its_receiver_while_it_is_of_now() {
    use sdr_remote_logic::state::RadioState;
    use sdr_remote_surface::Receiver;
    let file = settings_file();
    let mut p = Panel::new(&file, "");
    let (tx, rx) = tokio::sync::watch::channel(RadioState::default());
    p.app.state_rx = rx;
    let mut there = RadioState::default();
    there.connected = true;
    (p.app.vrx1_high_res_spectrum, p.app.vrx2_high_res_spectrum) = (true, true);
    (p.app.full_spectrum_bins, p.app.full_spectrum_center_hz, p.app.full_spectrum_span_hz) = (vec![1; 8], 7_100_000, 192_000);
    (p.app.rx2_full_spectrum_bins, p.app.rx2_full_spectrum_center_hz, p.app.rx2_full_spectrum_span_hz) = (vec![2; 8], 14_200_000, 384_000);
    let under = |p: &Panel, rx: Receiver| p.app.spectrum_of(rx).expect("a spectrum").backdrop.map(|b| (b.bins[0], b.center_hz, b.span_hz));
    let all = [Receiver::Rx1, Receiver::Vrx1, Receiver::Rx2, Receiver::Vrx2];
    for pass in 0..2 {
        p.app.full_spectrum_enabled = true;
        (p.app.full_row_at, p.app.rx2_full_row_at) = (None, None);
        assert!(all.iter().all(|rx| under(&p, *rx).is_none()), "pass {pass}: none came yet");
        (p.app.full_row_at, p.app.rx2_full_row_at) = (Some(Instant::now()), Some(Instant::now()));
        let rx1 = Some((1, 7_100_000.0, 192_000.0));
        let rx2 = Some((2, 14_200_000.0, 384_000.0));
        assert_eq!(all.map(|rx| under(&p, rx)), [rx1, rx1, rx2, rx2], "pass {pass}: each its own DDC's");
        // RX2's stopped coming: RX1's still lies under RX1 and VRX1.
        p.app.rx2_full_row_at = Some(Instant::now() - Duration::from_secs(5));
        assert_eq!(all.map(|rx| under(&p, rx)), [rx1, rx1, None, None], "pass {pass}: one that stopped coming");
        p.app.full_spectrum_enabled = false;
        p.app.rx2_full_row_at = Some(Instant::now());
        assert!(all.iter().all(|rx| under(&p, *rx).is_none()), "pass {pass}: switched off");
        // A new session on a link that stays up (the first sync connects, which resets the view).
        there.session_generation += 1;
        tx.send(there.clone()).unwrap();
        p.app.sync_state();
        p.app.full_spectrum_enabled = true;
        (p.app.full_spectrum_bins, p.app.rx2_full_spectrum_bins) = (vec![1; 8], vec![2; 8]);
        (p.app.full_spectrum_span_hz, p.app.rx2_full_spectrum_span_hz) = (192_000, 384_000);
        (p.app.full_row_at, p.app.rx2_full_row_at) = (Some(Instant::now()), Some(Instant::now()));
        assert_eq!(all.map(|rx| under(&p, rx)), [rx1, rx1, rx2, rx2], "pass {pass}: before the new session");
        there.session_generation += 1;
        tx.send(there.clone()).unwrap();
        p.app.sync_state();
        assert!(all.iter().all(|rx| under(&p, *rx).is_none()), "pass {pass}: one of the session before");
    }
}

/// A carousel on a MasterHub's roller, switched by a keypad key and shown on another: the key
/// switches it on to its first layer, the roller turns it, a PTT held on a third key stays on
/// through both and stops when it is let go in another layer; the key chosen shows the carousel
/// while it is on and its own function when it is off, and the switch key's release does nothing.
/// Neither key can be learned as a layer key, and the learning says why. Twice, without anything
/// in between.
#[test]
fn a_roller_carousel_switched_by_a_key_keeps_a_held_ptt() {
    let file = settings_file();
    let mut p = Panel::new(
        &file,
        "carousel:masterhub:R1:roller0:off:A,B:show:P1:key3:switch:P1:key2\nready:A\nready:B\nmasterhub:P1:key0:ptt\nmasterhub:P1:key3:mode_usb\n",
    );
    p.app.surface_modules.push(("R1".into(), Module::Roller, true));
    p.app.surface_modules.push(("P1".into(), Module::Keypad, true));
    let panel = p.app.surface_panel("R1");
    assert_eq!(p.app.surface_panel("P1"), panel, "one panel");
    let carousel = |active| Some(Strip::Carousel { layers: vec!["A".to_string(), "B".to_string()], active });
    for pass in 0..2 {
        assert_eq!(p.app.surface_layer_of_panel(&panel), None, "pass {pass}: the base");
        assert_eq!(p.screen("P1", 3).strip, None, "pass {pass}: off, the key shows its own");
        p.input("P1", "key0", InputValue::Press(true));
        assert!(p.app.thetis_latches.surface, "pass {pass}: held");
        p.input("P1", "key2", InputValue::Press(true));
        p.input("P1", "key2", InputValue::Press(false));
        assert_eq!(p.app.surface_layer_of_panel(&panel).as_deref(), Some("A"), "pass {pass}: on, its first layer");
        assert!(p.app.thetis_latches.surface, "pass {pass}: still held after the switch");
        p.input("R1", "roller0", InputValue::Relative(1));
        assert_eq!(p.app.surface_layer_of_panel(&panel).as_deref(), Some("B"), "pass {pass}: turned");
        assert!(p.app.thetis_latches.surface, "pass {pass}: still held after the turn");
        assert_eq!(p.screen("P1", 3).strip, carousel(Some(1)), "pass {pass}: the key chosen shows it");
        p.input("P1", "key0", InputValue::Press(false));
        assert!(!p.app.thetis_latches.surface && p.app.surface_memory.ptt.is_empty(), "pass {pass}: let go in another layer");
        p.input("P1", "key2", InputValue::Press(true));
        p.input("P1", "key2", InputValue::Press(false));
        assert_eq!(p.app.surface_layer_of_panel(&panel), None, "pass {pass}: off, back to the base");
        assert_eq!(p.screen("P1", 3).strip, None, "pass {pass}: off, the key is its own again");
        // Its switch is no layer key to learn: the learning says why and still asks.
        p.app.surface_learning_layer_key = Some(super::surface_screen::LearningKey::Layer(format!("C{pass}")));
        p.app.surface_window.shown = true;
        p.input("P1", "key2", InputValue::Press(true));
        assert_eq!(p.app.surface_learn_note, rust_i18n::t!("screen_carousel_press").to_string(), "pass {pass}: the switch is the carousel's");
        assert!(p.app.surface_config.layer_keys.is_empty() && p.app.surface_learning_layer_key.is_some(), "pass {pass}: still asked for");
        p.input("P1", "key2", InputValue::Press(false));
        // Nor the key it shows on, also while it is off.
        p.app.surface_learning_layer_key = Some(super::surface_screen::LearningKey::Layer(format!("C{pass}")));
        p.app.surface_window.shown = true;
        p.input("P1", "key3", InputValue::Press(true));
        assert_eq!(p.app.surface_learn_note, rust_i18n::t!("screen_carousel_screen").to_string(), "pass {pass}: the screen is the carousel's");
        assert!(p.app.surface_config.layer_keys.is_empty() && p.app.surface_learning_layer_key.is_some(), "pass {pass}: still asked for");
        p.app.surface_learning_layer_key = None;
        p.input("P1", "key3", InputValue::Press(false));
        // A function learned on the key it shows on while it is on: refused, and said so.
        p.press("P1", "key2");
        p.app.surface_learning = true;
        p.app.surface_learn_action = RadioFunction::NrToggle;
        p.app.surface_window.shown = true;
        p.app.surface_learn_note.clear();
        p.input("P1", "key3", InputValue::Press(true));
        assert_eq!(p.app.surface_learn_note, rust_i18n::t!("screen_carousel_screen").to_string(), "pass {pass}: a function on its screen while it is on");
        p.app.surface_learning = false;
        p.input("P1", "key3", InputValue::Press(false));
        p.press("P1", "key2");
    }
}

/// The same roller's carousel with the PTT in its switch mode, the PTT on a control the carousel
/// takes: the key it shows on (also in its first layer), switched on by its key; a key chosen in
/// the drawing as its switch; and the press of a knob whose carousel goes back from a chosen key to
/// that press; and a key chosen in the drawing as its screen while it is on, with the PTT only in
/// the layer it is in. Each time the carousel takes the control the PTT lets go, for nothing on that
/// control could switch it off again (a PTT on a key nothing takes staying is the phone's test of
/// the same rule). Twice.
#[test]
fn a_carousel_that_takes_a_control_with_a_ptt_on_it_lets_go() {
    use super::surface_screen::CarouselPick;
    use sdr_remote_surface::mapping::Slot;
    let text = "option:ptt_toggle:1\ncarousel:masterhub:R1:roller0:off:A,B:show:P1:key3:switch:P1:key2\ncarousel:masterhub:K1:knob0:off:A,B:switch:P1:key6\nready:A\nready:B\n\
        masterhub:P1:key3:ptt\nin:A:masterhub:P1:key3:ptt\n";
    let file = settings_file();
    let mut p = Panel::new(&file, text);
    for (serial, module) in [("R1", Module::Roller), ("P1", Module::Keypad), ("K1", Module::Knob)] {
        p.app.surface_modules.push((serial.into(), module, true));
    }
    let tap = |p: &mut Panel, serial: &str, control: &str| {
        p.input(serial, control, InputValue::Press(true));
        p.input(serial, control, InputValue::Press(false));
    };
    for pass in 0..2 {
        // The key it shows on.
        tap(&mut p, "P1", "key3");
        assert!(p.app.thetis_latches.surface, "pass {pass}: switched on");
        tap(&mut p, "P1", "key2");
        p.frame();
        assert!(!p.app.thetis_latches.surface, "pass {pass}: the carousel on took its key");
        tap(&mut p, "P1", "key2");
        // A key chosen as the switch in the drawing.
        let key = format!("key{}", 7 + pass);
        p.app.surface_config.set_in(None, "masterhub", "P1", &key, RadioFunction::Ptt);
        p.app.save_surface_config();
        tap(&mut p, "P1", &key);
        assert!(p.app.thetis_latches.surface, "pass {pass} {key}: switched on");
        p.app.surface_picking_carousel = Some(("R1".to_string(), CarouselPick::Switch));
        p.app.surface_window_click("P1", &key);
        p.frame();
        assert_eq!(p.app.surface_config.carousel_of("R1").and_then(|c| c.switch.clone()), Some(("P1".to_string(), key.clone())), "pass {pass}: chosen");
        assert!(!p.app.thetis_latches.surface, "pass {pass} {key}: the switch took it");
        assert!(p.app.surface_config.set_carousel_switch("R1", Some(("P1".to_string(), "key2".to_string()))));
        // The press of a knob, its own again.
        p.app.surface_config.set_in(None, "masterhub", "K1", "knobpress0", RadioFunction::Ptt);
        p.app.save_surface_config();
        tap(&mut p, "K1", "knobpress0");
        assert!(p.app.thetis_latches.surface, "pass {pass}: on the knob's press");
        assert!(p.app.surface_config.set_carousel_switch("K1", None));
        p.app.save_surface_config();
        p.frame();
        assert!(!p.app.thetis_latches.surface, "pass {pass}: the press switches the carousel now");
        assert!(p.app.surface_config.slot("masterhub", "K1", "knobpress0", None) == Some(Slot::CarouselSwitch), "pass {pass}");
        assert!(p.app.surface_config.set_carousel_switch("K1", Some(("P1".to_string(), "key6".to_string()))));
        p.app.save_surface_config();
        // A key chosen as its screen while it is on, the PTT on it only in its first layer.
        p.app.surface_config.set_in(Some("A"), "masterhub", "P1", "key10", RadioFunction::Ptt);
        p.app.save_surface_config();
        tap(&mut p, "P1", "key2");
        tap(&mut p, "P1", "key10");
        assert!(p.app.thetis_latches.surface, "pass {pass}: switched on in its layer");
        p.app.surface_picking_carousel = Some(("R1".to_string(), CarouselPick::Show));
        p.app.surface_window_click("P1", "key10");
        p.frame();
        assert_eq!(p.app.surface_config.carousel_of("R1").and_then(|c| c.display.clone()), Some(("P1".to_string(), "key10".to_string())), "pass {pass}: shown there");
        assert!(!p.app.thetis_latches.surface, "pass {pass}: its screen took it");
        assert!(p.app.surface_config.set_carousel_display("R1", Some(("P1".to_string(), "key3".to_string()))));
        p.app.save_surface_config();
        tap(&mut p, "P1", "key2");
        // Nothing new taken: with the roller's carousel on (its screen has a PTT), a PTT switched
        // on elsewhere stays through the frames and through the knob's carousel switched on.
        tap(&mut p, "P1", "key2");
        for layer in [None, Some("A")] {
            p.app.surface_config.set_in(layer, "masterhub", "P1", "key9", RadioFunction::Ptt);
        }
        p.app.save_surface_config();
        tap(&mut p, "P1", "key9");
        assert!(p.app.thetis_latches.surface, "pass {pass}: switched on in the carousel's layer");
        p.frame();
        assert!(p.app.thetis_latches.surface, "pass {pass}: through a frame");
        tap(&mut p, "P1", "key6");
        p.frame();
        assert!(p.app.thetis_latches.surface, "pass {pass}: through another carousel on");
        tap(&mut p, "P1", "key6");
        tap(&mut p, "P1", "key9");
        assert!(!p.app.thetis_latches.surface, "pass {pass}: off by its key");
        tap(&mut p, "P1", "key2");
    }
}

/// A key being chosen for a carousel stays while the window is drawn and stops in a frame that does
/// not draw it, as a screen being chosen does. Twice.
#[test]
fn choosing_a_key_for_a_carousel_stops_when_nothing_shows_it() {
    use super::surface_screen::CarouselPick;
    let file = settings_file();
    let mut p = Panel::new(&file, "carousel:masterhub:R1:roller0:off:A,B\nready:A\nready:B\n");
    for pass in 0..2 {
        p.app.surface_picking_carousel = Some(("R1".to_string(), CarouselPick::Switch));
        for frame in 0..2 {
            p.app.surface_window.shown = true;
            p.frame();
            assert!(p.app.surface_picking_carousel.is_some(), "pass {pass}, frame {frame}: the window drawn");
        }
        p.frame();
        assert!(p.app.surface_picking_carousel.is_none(), "pass {pass}: drawn nowhere, it stops");
    }
}

/// A carousel that takes a key with the TUNE of Thetis on it stops a TUNE started here: the key it
/// shows on as it is switched on, also with the link down then (stopped as it is back), and a key
/// chosen in the drawing as its switch. Another carousel switched on that newly takes a key
/// without a TUNE leaves the TUNE on. A change of the panel file that takes the TUNE off its key
/// leaves it on as well (it stops only where a carousel takes the key). Twice.
#[test]
fn a_carousel_that_takes_a_key_with_the_tune_on_it_stops_the_tune() {
    use super::surface_screen::CarouselPick;
    use sdr_remote_logic::state::RadioState;
    let text = "carousel:masterhub:R1:roller0:off:A,B:show:P1:key3:switch:P1:key2\ncarousel:masterhub:K1:knob0:off:A,B:show:P1:key5\nready:A\nready:B\n\
        masterhub:P1:key3:tune_toggle\nmasterhub:P1:key4:tune_toggle\n";
    let file = settings_file();
    let mut p = Panel::new(&file, text);
    for (serial, module) in [("R1", Module::Roller), ("P1", Module::Keypad), ("K1", Module::Knob)] {
        p.app.surface_modules.push((serial.into(), module, true));
    }
    let mut there = RadioState::default();
    (there.connected, there.power_on, there.thetis_configured) = (true, true, true);
    let (tx, rx) = tokio::sync::watch::channel(there);
    p.app.state_rx = rx;
    let tap = |p: &mut Panel, serial: &str, control: &str| {
        p.input(serial, control, InputValue::Press(true));
        p.input(serial, control, InputValue::Press(false));
    };
    let off = format!("{:?}", Command::ThetisTune(false));
    for pass in 0..2 {
        // The key it shows on.
        tap(&mut p, "P1", "key3");
        assert!(p.app.thetis_tune_button.shown(), "pass {pass}: on");
        p.sent();
        tap(&mut p, "P1", "key2");
        p.frame();
        assert!(!p.app.thetis_tune_button.shown(), "pass {pass}: the carousel on took its key");
        assert!(p.sent().contains(&off), "pass {pass}: sent");
        tap(&mut p, "P1", "key2");
        // The same with the link down as the carousel takes the key: stopped as it is back, also
        // when it is back as a new session, seen a frame before the link is. The state goes through
        // `sync_state` each time, as every frame of the client takes it.
        let state = |p: &mut Panel, change: &dyn Fn(&mut RadioState)| {
            tx.send_modify(|s| change(s));
            p.app.sync_state();
            p.frame();
        };
        for new_session in [false, true] {
            let at = format!("pass {pass}, new session {new_session}");
            tap(&mut p, "P1", "key3");
            assert!(p.app.thetis_tune_button.shown(), "{at}: on, the link up");
            state(&mut p, &|s| s.connected = false);
            tap(&mut p, "P1", "key2");
            p.frame();
            assert!(p.app.thetis_tune_button.shown(), "{at}: no link, not stopped yet");
            assert!(!p.sent().contains(&off), "{at}: nothing sent without a link");
            if new_session {
                state(&mut p, &|s| s.session_generation += 1);
            }
            state(&mut p, &|s| (s.connected, s.thetis_tune, s.thetis_tune_known) = (true, true, true));
            assert!(!p.app.thetis_tune_button.holds_ours(), "{at}: the link back, stopped");
            assert!(p.sent().contains(&off), "{at}: sent as the link is back");
            state(&mut p, &|s| s.thetis_tune = false);
            assert!(!p.app.thetis_tune_button.shown(), "{at}: off");
            tap(&mut p, "P1", "key2");
        }
        // A key chosen as its switch in the drawing.
        tap(&mut p, "P1", "key4");
        assert!(p.app.thetis_tune_button.shown(), "pass {pass}: on by another key");
        p.app.surface_picking_carousel = Some(("R1".to_string(), CarouselPick::Switch));
        p.app.surface_window_click("P1", "key4");
        p.frame();
        assert!(!p.app.thetis_tune_button.shown(), "pass {pass}: the switch took it");
        assert!(p.app.surface_config.set_carousel_switch("R1", Some(("P1".to_string(), "key2".to_string()))));
        assert!(p.app.surface_config.set_in(None, "masterhub", "P1", "key4", RadioFunction::TuneToggle));
        p.app.save_surface_config();
        p.frame();
        // Nothing with a TUNE taken: the knob's carousel newly takes key5, which has none.
        tap(&mut p, "P1", "key4");
        assert!(p.app.thetis_tune_button.shown(), "pass {pass}: on again");
        tap(&mut p, "K1", "knobpress0");
        p.frame();
        assert!(p.app.thetis_tune_button.shown(), "pass {pass}: through another carousel on");
        tap(&mut p, "K1", "knobpress0");
        // The TUNE taken off its key by a change of the file: it stays on.
        let i = p.app.surface_config.mappings.iter().position(|m| m.control == "key4").expect("the TUNE key");
        p.app.surface_remove_mapping(i);
        p.frame();
        assert!(p.app.thetis_tune_button.shown(), "pass {pass}: a change of the file leaves it on");
        assert!(p.app.surface_config.set_in(None, "masterhub", "P1", "key4", RadioFunction::TuneToggle));
        p.app.save_surface_config();
        p.frame();
        tap(&mut p, "P1", "key4");
        assert!(!p.app.thetis_tune_button.shown(), "pass {pass}: off by its key");
    }
}

/// A carousel on the dial shows on the dial's own screen while it is on, the dial turning it, and
/// the dial is its own again when it is off. Twice.
#[test]
fn a_carousel_on_the_dial_shows_on_the_dial() {
    let file = settings_file();
    let mut p = Panel::new(&file, "carousel:masterhub:D1:dial:off:A,B\nready:A\nready:B\n");
    p.app.surface_modules.push(("D1".into(), Module::Dial, true));
    let panel = p.app.surface_panel("D1");
    let carousel = |active| Some(Strip::Carousel { layers: vec!["A".to_string(), "B".to_string()], active });
    for pass in 0..2 {
        assert_eq!(p.screen("D1", 0).strip, None, "pass {pass}: off");
        p.press("D1", "dialpress");
        assert_eq!(p.app.surface_layer_of_panel(&panel).as_deref(), Some("A"), "pass {pass}");
        assert_eq!(p.screen("D1", 0).strip, carousel(Some(0)), "pass {pass}: on the dial");
        p.input("D1", "dial", InputValue::Relative(1));
        assert_eq!(p.screen("D1", 0).strip, carousel(Some(1)), "pass {pass}: turned");
        p.press("D1", "dialpress");
        assert_eq!(p.app.surface_layer_of_panel(&panel), None, "pass {pass}: off, the base");
    }
}

/// A key with a receiver's meter chosen to show a carousel: while the carousel is on it shows the
/// carousel and a press there does not change the meter's view; off, the press changes it again.
/// Twice.
#[test]
fn a_meter_key_showing_a_carousel_takes_no_press_for_its_meter() {
    let file = settings_file();
    let mut p = Panel::new(&file, "option:layered_displays:1\nmasterhub:P1:key3:rx1_meter\ncarousel:masterhub:K1:knob0:off:A:base:show:P1:key3\nready:A\n");
    p.app.surface_modules.push(("K1".into(), Module::Knob, true));
    p.app.surface_modules.push(("P1".into(), Module::Keypad, true));
    let view = |p: &Panel| p.app.surface_config.view_of("P1", "key3", None);
    for pass in 0..2 {
        let before = view(&p);
        p.press("P1", "key3");
        assert_ne!(view(&p), before, "pass {pass}: off, the press is the meter's");
        p.press("K1", "knobpress0");
        assert!(matches!(p.screen("P1", 3).strip, Some(Strip::Carousel { .. })), "pass {pass}: in sight on the key");
        let on = view(&p);
        p.press("P1", "key3");
        assert_eq!(view(&p), on, "pass {pass}: on, the meter takes no press");
        p.press("K1", "knobpress0");
        assert!(p.screen("P1", 3).strip.is_none(), "pass {pass}: out of sight");
    }
}

/// A frame while the drawing is open: the carousel wizard lives there and stops when it is not
/// drawn.
fn carousel_wizard_frame(p: &mut Panel) {
    p.app.surface_window.shown = true;
    p.frame();
}

/// The carousel wizard adds a Layer carousel one question at a time, changes it with the same
/// questions answered as it is, and takes it away. A roller has no screen and no press of its own,
/// so both are keys clicked in the drawing; a click the question does not take says why and
/// changes nothing, and Next waits for an answer. Nothing is in the file before Done. Twice.
#[test]
fn the_carousel_wizard_adds_changes_and_removes_a_layer_carousel() {
    use super::surface_screen::wizard::WizardStep;
    let file = settings_file();
    let mut p = Panel::new(&file, "");
    p.app.surface_modules.push(("R1".into(), Module::Roller, true));
    p.app.surface_shown_panel = p.app.surface_panel("R1");
    let step = |p: &Panel| p.app.surface_carousel_wizard.as_ref().map(|w| w.step);
    let note = |p: &Panel| p.app.surface_carousel_wizard.as_ref().map(|w| w.note.clone()).unwrap_or_default();
    let key = |k: &str| Some(("P1".to_string(), k.to_string()));
    for pass in 0..2 {
        p.app.surface_carousel_wizard_start(None, false);
        carousel_wizard_frame(&mut p);
        assert_eq!(step(&p), Some(WizardStep::Knob), "pass {pass}: no N4 Pro, no question of the kind");
        assert_eq!(p.app.surface_carousel_wizard_takes("P1", "key1"), Some(false), "pass {pass}: a key turns nothing");
        assert_eq!(p.app.surface_carousel_wizard_takes("R1", "roller0"), Some(true), "pass {pass}");
        p.app.surface_window_click("P1", "key1");
        assert!(!note(&p).is_empty(), "pass {pass}: said why");
        p.app.surface_carousel_wizard_next();
        assert_eq!(step(&p), Some(WizardStep::Knob), "pass {pass}: not on before it is answered");
        p.app.surface_window_click("R1", "roller0");
        p.app.surface_carousel_wizard_next();
        assert_eq!(step(&p), Some(WizardStep::Layers), "pass {pass}");
        p.app.surface_carousel_wizard_next();
        assert_eq!(step(&p), Some(WizardStep::Layers), "pass {pass}: no layer yet");
        p.app.surface_carousel_wizard.as_mut().unwrap().layers = vec!["A".into(), "B".into()];
        p.app.surface_carousel_wizard_next();
        assert_eq!(step(&p), Some(WizardStep::Show), "pass {pass}");
        p.app.surface_carousel_wizard_next();
        assert_eq!(step(&p), Some(WizardStep::Show), "pass {pass}: a roller has no screen of its own");
        assert_eq!(p.app.surface_carousel_wizard_takes("P1", "key3"), None, "pass {pass}: no click asked before a key is to be chosen");
        p.app.surface_carousel_wizard.as_mut().unwrap().picking = true;
        assert_eq!(p.app.surface_carousel_wizard_takes("P1", "key3"), Some(true), "pass {pass}");
        assert_eq!(p.app.surface_carousel_wizard_takes("R1", "roller0"), Some(false), "pass {pass}: no key");
        p.app.surface_window_click("R1", "roller0");
        assert_eq!(note(&p), rust_i18n::t!("screen_wizard_not_here").to_string(), "pass {pass}: a knob is no key for it");
        p.app.surface_window_click("P1", "key3");
        assert_eq!(p.app.surface_carousel_wizard.as_ref().unwrap().display, key("key3"), "pass {pass}");
        p.app.surface_carousel_wizard_next();
        assert_eq!(step(&p), Some(WizardStep::Switch), "pass {pass}");
        p.app.surface_carousel_wizard_next();
        assert_eq!(step(&p), Some(WizardStep::Switch), "pass {pass}: a roller has no press of its own");
        p.app.surface_carousel_wizard.as_mut().unwrap().picking = true;
        p.app.surface_window_click("P1", "key2");
        p.app.surface_carousel_wizard_next();
        assert_eq!(step(&p), Some(WizardStep::Done), "pass {pass}");
        carousel_wizard_frame(&mut p);
        assert!(p.app.surface_config.carousel_of("R1").is_none(), "pass {pass}: nothing in the file before Done");
        p.app.surface_carousel_wizard_done();
        assert!(p.app.surface_carousel_wizard.is_none(), "pass {pass}");
        let c = p.app.surface_config.carousel_of("R1").cloned().expect("the carousel");
        assert_eq!((c.knob.as_str(), c.layers.clone(), c.display.clone(), c.switch.clone()), ("roller0", vec!["A".to_string(), "B".to_string()], key("key3"), key("key2")), "pass {pass}");
        // Changed: the same questions, answered as it is.
        p.app.surface_carousel_wizard_start(Some("R1".into()), false);
        carousel_wizard_frame(&mut p);
        let w = p.app.surface_carousel_wizard.clone().unwrap();
        assert_eq!((w.step, w.layers.clone(), w.display.clone(), w.switch.clone()), (WizardStep::Knob, c.layers.clone(), c.display.clone(), c.switch.clone()), "pass {pass}");
        p.app.surface_carousel_wizard.as_mut().unwrap().layers = vec!["B".into(), "A".into()];
        for _ in 0..4 {
            p.app.surface_carousel_wizard_next();
        }
        assert_eq!(step(&p), Some(WizardStep::Done), "pass {pass}");
        p.app.surface_carousel_wizard_done();
        let c = p.app.surface_config.carousel_of("R1").cloned().expect("the carousel");
        assert_eq!((c.layers.clone(), c.display.clone(), c.switch.clone()), (vec!["B".to_string(), "A".to_string()], key("key3"), key("key2")), "pass {pass}: changed, the rest kept");
        // Taken away: its layers go with it when asked so.
        p.app.surface_carousel_wizard_start(Some("R1".into()), false);
        p.app.surface_carousel_wizard_remove();
        if p.app.surface_cut_ask.is_some() {
            p.app.surface_cut_answer(CutAnswer::RemoveToo);
        }
        assert!(p.app.surface_config.carousel_of("R1").is_none(), "pass {pass}: away");
        assert!(p.app.surface_carousel_wizard.is_none(), "pass {pass}");
    }
}

/// Every way out of the carousel wizard but Done leaves the panel file as it was: Cancel,
/// Escape, the window closed, the window not drawn, the window showing another panel, and the
/// window minimised. Each from its last step, twice.
#[test]
fn every_way_out_of_the_carousel_wizard_leaves_the_file_as_it_was() {
    use super::surface_screen::wizard::WizardStep;
    let file = settings_file();
    let mut p = Panel::new(&file, "carousel:masterhub:K1:knob0:off:A\nready:A\n");
    p.app.surface_modules.push(("R1".into(), Module::Roller, true));
    let panel = p.app.surface_panel("R1");
    p.app.surface_shown_panel = panel.clone();
    let ctx = egui::Context::default();
    let draw = |p: &mut Panel, ctx: &egui::Context, escape: bool| {
        let mut input = egui::RawInput::default();
        if escape {
            input.events.push(egui::Event::Key { key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() });
        }
        let _ = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| p.app.render_carousel_wizard(ui, &[]));
        });
    };
    for pass in 0..2 {
        for way in ["cancel", "escape", "window closed", "window not drawn", "another panel", "minimised"] {
            let before = p.app.surface_config.clone();
            for changing in [None, Some("K1".to_string())] {
                p.app.surface_carousel_wizard_start(changing.clone(), false);
                if changing.is_none() {
                    assert_eq!(p.app.surface_carousel_wizard_takes("K1", "knob1"), Some(false), "pass {pass} {way}: a module with a carousel already");
                    p.app.surface_window_click("K1", "knob1");
                    assert_eq!(p.app.surface_carousel_wizard.as_ref().unwrap().note, rust_i18n::t!("screen_wizard_has_one").to_string(), "pass {pass} {way}: said so");
                    p.app.surface_window_click("R1", "roller0");
                }
                let w = p.app.surface_carousel_wizard.as_mut().unwrap();
                w.layers = vec!["X".into()];
                w.display = Some(("P1".into(), "key3".into()));
                w.switch = Some(("P1".into(), "key2".into()));
                w.step = WizardStep::Done;
                draw(&mut p, &ctx, false);
                assert!(p.app.surface_carousel_wizard.is_some(), "pass {pass} {way}: drawn, it runs");
                match way {
                    "cancel" => p.app.surface_carousel_wizard_cancel("cancelled"),
                    "escape" => draw(&mut p, &ctx, true),
                    "window closed" => p.app.close_surface_window(),
                    "window not drawn" => p.frame(),
                    "minimised" => {
                        let mut input = egui::RawInput::default();
                        input.viewports.insert(egui::ViewportId::ROOT, egui::ViewportInfo { minimized: Some(true), ..Default::default() });
                        let _ = ctx.run(input, |ctx| p.app.render_surface_drawing(ctx));
                        // The frame around it, as in the client: it takes the drawing in.
                        p.frame();
                    }
                    _ => {
                        p.app.surface_shown_panel = "another".into();
                        draw(&mut p, &ctx, false);
                        p.app.surface_shown_panel = panel.clone();
                    }
                }
                assert!(p.app.surface_carousel_wizard.is_none(), "pass {pass} {way} {changing:?}: stopped");
                assert_eq!(p.app.surface_config, before, "pass {pass} {way} {changing:?}: the file as it was");
            }
        }
    }
}

/// Every way out of the group wizard but Done leaves the panel file as it was: Cancel, Escape, the
/// window closed, the window not drawn, the window showing another panel, another layer on, the
/// window minimised, and its module gone (one of another panel gone first: it runs on). A new group and one changed, each from its last step, twice.
#[test]
fn every_way_out_of_the_group_wizard_leaves_the_file_as_it_was() {
    use super::surface_screen::group_wizard::GroupStep;
    use sdr_remote_logic::panel_frame::{event, PanelEvent};
    let file = settings_file();
    let mut p = Panel::new(&file, "group:Vol:P1:key1\nmember:Vol:K1:knob0:P1:key5:rx1_volume\nready:B\n");
    p.app.surface_modules.push(("P1".into(), Module::Keypad, true));
    let panel = p.app.surface_panel("P1");
    p.app.surface_shown_panel = panel.clone();
    let ctx = egui::Context::default();
    let draw = |p: &mut Panel, ctx: &egui::Context, escape: bool| {
        let mut input = egui::RawInput::default();
        if escape {
            input.events.push(egui::Event::Key { key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() });
        }
        let shown = p.app.surface_shown_panel.clone();
        let _ = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| p.app.render_groups(ui, &shown));
        });
    };
    for pass in 0..2 {
        for way in ["cancel", "escape", "window closed", "window not drawn", "another panel", "another layer", "minimised", "module gone"] {
            let before = p.app.surface_config.clone();
            for changing in [None, Some("Vol".to_string())] {
                p.app.surface_group_wizard_start(changing.clone(), false);
                let w = p.app.surface_group_wizard.as_mut().expect("runs");
                w.name = changing.clone().unwrap_or_else(|| "New".into());
                w.key = Some(("P1".into(), "key3".into()));
                w.step = GroupStep::Done;
                draw(&mut p, &ctx, false);
                assert!(p.app.surface_group_wizard.is_some(), "pass {pass} {way} {changing:?}: drawn, it runs");
                match way {
                    "cancel" => p.app.surface_group_wizard_cancel("cancelled"),
                    "escape" => draw(&mut p, &ctx, true),
                    "window closed" => p.app.close_surface_window(),
                    "window not drawn" => p.frame(),
                    "minimised" => {
                        let mut input = egui::RawInput::default();
                        input.viewports.insert(egui::ViewportId::ROOT, egui::ViewportInfo { minimized: Some(true), ..Default::default() });
                        let _ = ctx.run(input, |ctx| p.app.render_surface_drawing(ctx));
                        p.frame();
                    }
                    "module gone" => {
                        // A module of another panel first: the wizard runs on.
                        event(&mut p.app, PanelEvent::Appeared { serial: "N4".into(), module: Module::N4Pro, software_ok: true });
                        assert_ne!(p.app.surface_panel("N4"), panel, "another panel's module");
                        event(&mut p.app, PanelEvent::Gone { serial: "N4".into() });
                        assert!(p.app.surface_group_wizard.is_some(), "pass {pass} {changing:?}: another panel's module gone, it runs");
                        event(&mut p.app, PanelEvent::Gone { serial: "P1".into() });
                        if !p.app.surface_modules.iter().any(|(s, _, _)| s == "P1") {
                            p.app.surface_modules.push(("P1".into(), Module::Keypad, true));
                        }
                    }
                    "another panel" => {
                        p.app.surface_shown_panel = "another".into();
                        p.app.surface_group_wizard_still_here();
                        p.app.surface_shown_panel = panel.clone();
                    }
                    _ => {
                        p.app.surface_layers.insert(panel.clone(), "B".into());
                        p.app.surface_group_wizard_still_here();
                        p.app.surface_layers.remove(&panel);
                    }
                }
                assert!(p.app.surface_group_wizard.is_none(), "pass {pass} {way} {changing:?}: stopped");
                assert_eq!(p.app.surface_config, before, "pass {pass} {way} {changing:?}: the file as it was");
            }
        }
    }
}

/// Both ways out of the panel window, closed and not drawn a frame, let go of the same, by one function
/// (`surface_window_gone`): what waits for a press and a carousel's key being chosen (and with them a
/// panel PTT, only then), the question about a change and the questions whether a layer or a group may
/// be removed. Each way twice. The carousel wizard's start stops what waits and lets a PTT go as well.
#[test]
fn both_ways_out_of_the_window_let_go_of_the_same() {
    let file = settings_file();
    let mut p = Panel::new(&file, "");
    p.app.surface_modules.push(("P1".into(), Module::Keypad, true));
    let panel = p.app.surface_panel("P1");
    p.app.surface_shown_panel = panel.clone();
    for way in ["window closed", "window not drawn"] {
        for pass in 0..2 {
            for what in ["learning", "a carousel's key", "a question", "a layer removed", "a group removed"] {
                match what {
                    "learning" => p.app.surface_learning = true,
                    "a carousel's key" => p.app.surface_picking_carousel = Some(("P1".to_string(), super::surface_screen::CarouselPick::Show)),
                    "a question" => p.app.surface_cut_ask = Some(CutAsk { cut: WindowCut::RemoveLayer("menu".into()), panel: panel.clone(), before: p.app.surface_config.clone(), stranded: Vec::new(), removed: Vec::new(), by_wizard: false }),
                    "a layer removed" => p.app.surface_remove_ask = Some("L".into()),
                    _ => p.app.surface_group_removing = Some("G".into()),
                }
                // A PTT held on the panel, and a frequency being chosen that `surface_release_ptt` drops with it.
                p.app.ub_chosen = Some((14_100, std::time::Instant::now()));
                p.app.tx_latches(0).0.surface = true;
                match way {
                    "window closed" => p.app.close_surface_window(),
                    _ => p.frame(),
                }
                assert!(!p.app.surface_waits_for_a_press(), "{way} pass {pass} {what}: nothing waits");
                let waited = what == "learning" || what == "a carousel's key";
                assert_eq!(p.app.ub_chosen.is_none(), waited, "{way} pass {pass} {what}: a panel PTT let go when something waited, and only then");
                assert_eq!(p.app.tx_latches(0).0.surface, !waited, "{way} pass {pass} {what}: the latch itself");
                p.app.ub_chosen = None;
                p.app.tx_latches(0).0.surface = false;
                assert!(p.app.surface_cut_ask.is_none(), "{way} pass {pass} {what}: no question");
                assert!(p.app.surface_group_removing.is_none() && p.app.surface_remove_ask.is_none(), "{way} pass {pass} {what}: no removing");
            }
        }
    }
    for pass in 0..2 {
        p.app.surface_learning = true;
        p.app.ub_chosen = Some((14_100, std::time::Instant::now()));
        p.app.surface_carousel_wizard_start(None, false);
        assert!(p.app.surface_carousel_wizard.is_some(), "pass {pass}: the carousel wizard runs");
        assert!(!p.app.surface_waits_for_a_press() && p.app.ub_chosen.is_none(), "pass {pass}: learning stopped, a PTT let go");
        p.app.surface_carousel_wizard_cancel("the test");
    }
    let code = |src: &str| sdr_remote_core::source_text::production_code(src);
    let (tab, window) = (code(include_str!("surface_screen.rs")), code(include_str!("surface_screen/window.rs")));
    assert_eq!(tab.matches("self.surface_window_gone(").count() + window.matches("self.surface_window_gone(").count(), 2, "the two ways out");
    for what in ["self.surface_group_removing = None;", "self.surface_cut_ask.take()"] {
        assert_eq!(window.matches(what).count(), 0, "{what}: not in the window, it calls the one list");
    }
}

/// The wizard of a Swipe carousel: on a panel with an N4 Pro it first asks which kind, then only
/// the layer (the panel's one N4 Pro is chosen already), shows which knobs keep their place, and
/// puts functions on places: one on knob 1, and on new places past the four knobs, a press on its
/// zone unless it is put on the knob's press. The new places' numbers it shows are those the file
/// makes. Changed, it takes them away again by their numbers. Twice.
#[test]
fn the_carousel_wizard_puts_functions_on_the_places_of_a_swipe_list_and_takes_them_away() {
    use super::surface_screen::wizard::{with_places, NewPlace, WizardKind, WizardStep};
    let file = settings_file();
    let mut p = Panel::new(&file, "");
    p.app.surface_modules.push(("N1".into(), Module::N4Pro, true));
    p.app.surface_shown_panel = p.app.surface_panel("N1");
    let step = |p: &Panel| p.app.surface_carousel_wizard.as_ref().map(|w| w.step);
    let places = |p: &Panel| p.app.surface_config.swipe_list("N1", None).map(|l| l.places);
    for pass in 0..2 {
        p.app.surface_carousel_wizard_start(None, false);
        carousel_wizard_frame(&mut p);
        assert_eq!(step(&p), Some(WizardStep::Kind), "pass {pass}: an N4 Pro, so the kind first");
        p.app.surface_carousel_wizard.as_mut().unwrap().kind = WizardKind::Swipe;
        p.app.surface_carousel_wizard_next();
        assert_eq!(step(&p), Some(WizardStep::SwipeLayer), "pass {pass}");
        assert_eq!(p.app.surface_carousel_wizard.as_ref().unwrap().module.as_deref(), Some("N1"), "pass {pass}: the one N4 Pro, not asked");
        p.app.surface_carousel_wizard_next();
        assert_eq!(step(&p), Some(WizardStep::SwipeKnobs), "pass {pass}");
        p.app.surface_carousel_wizard_next();
        assert_eq!(step(&p), Some(WizardStep::SwipePlaces), "pass {pass}");
        {
            let w = p.app.surface_carousel_wizard.as_mut().unwrap();
            w.added = vec![NewPlace::of(RadioFunction::AnfToggle), NewPlace::of(RadioFunction::Drive), NewPlace { f: RadioFunction::NrToggle, on_the_knob: true }];
            w.on_knobs = vec![(0, NewPlace::of(RadioFunction::TxGain))];
        }
        let went = with_places(&p.app.surface_config, p.app.surface_carousel_wizard.as_ref().unwrap()).expect("goes").1;
        assert_eq!(went, ["strip4", "knob5", "knobpress6"], "pass {pass}: the controls the new places go on, as the wizard shows them");
        p.app.surface_carousel_wizard_next();
        assert_eq!(step(&p), Some(WizardStep::Done), "pass {pass}");
        assert_eq!(places(&p), None, "pass {pass}: nothing in the file before Done");
        p.app.surface_carousel_wizard_done();
        assert!(p.app.surface_carousel_wizard.is_none(), "pass {pass}: done");
        assert_eq!(places(&p), Some(vec![0, 1, 2, 3, 4, 5, 6]), "pass {pass}: three places past the knobs");
        let of = |c: &str| p.app.surface_config.function_of("n4pro", "N1", c, None);
        assert_eq!((of("strip4"), of("knobpress4")), (Some(RadioFunction::AnfToggle), None), "pass {pass}: a press on its zone");
        assert_eq!(of("knob5"), Some(RadioFunction::Drive), "pass {pass}: a turn on the knob");
        assert_eq!(p.app.surface_config.display_in("N1", "knob5", None).map(|d| d.screen.clone()).as_deref(), Some("strip5"), "pass {pass}: its turn shown on the strip above it");
        assert_eq!((of("knobpress6"), of("strip6")), (Some(RadioFunction::NrToggle), None), "pass {pass}: a press on the knob, as chosen");
        assert_eq!(of("knob0"), Some(RadioFunction::TxGain), "pass {pass}: knob 1");
        // Changed: the new places taken away by their numbers, knob 1 as it is.
        p.app.surface_carousel_wizard_start(Some("N1".into()), true);
        carousel_wizard_frame(&mut p);
        assert_eq!(step(&p), Some(WizardStep::SwipeLayer), "pass {pass}: changing asks no kind");
        p.app.surface_carousel_wizard_next();
        p.app.surface_carousel_wizard_next();
        p.app.surface_carousel_wizard.as_mut().unwrap().removed = vec![6, 4, 5];
        p.app.surface_carousel_wizard_next();
        assert_eq!(step(&p), Some(WizardStep::Done), "pass {pass}");
        p.app.surface_carousel_wizard_done();
        assert_eq!(places(&p), None, "pass {pass}: taken away again");
        assert!(p.app.surface_config.set_in(None, "n4pro", "N1", "knob0", RadioFunction::TxGain), "pass {pass}");
        let i = p.app.surface_config.mappings.iter().position(|m| m.control == "knob0").expect("knob 1");
        p.app.surface_remove_mapping(i);
    }
}

/// The places step of the wizard offers only what would go where it is chosen for (no PTT, whose
/// zone and press tell no release), and says of a press that a carousel's knob going with the list
/// makes dead that it can go to its zone, which Done does. A place struck through that the list no
/// longer has at Done refuses Done: the wizard stays with the note and the file as it was. Twice.
#[test]
fn the_wizard_s_places_say_what_the_file_makes_of_them() {
    use super::surface_screen::wizard::{with_places, NewPlace, WizardStep};
    let file = settings_file();
    let text = "carousel:n4pro:N1:knob3:off:A,B\nready:A\nready:B\nn4pro:N1:knobpress11:nr_toggle\nn4pro:N1:knob4:drive\n";
    let mut p = Panel::new(&file, text);
    p.app.surface_modules.push(("N1".into(), Module::N4Pro, true));
    p.app.surface_shown_panel = p.app.surface_panel("N1");
    let ctx = egui::Context::default();
    for pass in 0..2 {
        p.app.surface_carousel_wizard_start(Some("N1".into()), true);
        p.app.surface_carousel_wizard_next();
        p.app.surface_carousel_wizard_next();
        assert_eq!(p.app.surface_carousel_wizard.as_ref().map(|w| w.step), Some(WizardStep::SwipePlaces), "pass {pass}");
        // Drawn once, the list is worked out.
        p.app.surface_window.shown = true;
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| p.app.render_carousel_wizard(ui, &[]));
        });
        let offer = p.app.surface_carousel_wizard.as_ref().and_then(|w| w.offer.clone()).map(|(_, o)| o).expect("an offer");
        assert!(offer.contains(&RadioFunction::AnfToggle) && offer.contains(&RadioFunction::Drive), "pass {pass}");
        assert!(!offer.contains(&RadioFunction::Ptt) && !offer.contains(&RadioFunction::YaesuPtt), "pass {pass}: no PTT on a place");
        let mut ptt = p.app.surface_carousel_wizard.clone().unwrap();
        ptt.added = vec![NewPlace::of(RadioFunction::Ptt)];
        assert_eq!(with_places(&p.app.surface_config, &ptt).err(), Some("screen_wizard_place_refused"), "pass {pass}");
        assert_eq!(p.app.surface_config.presses_under_the_carousel("N1", None), [(11, true)], "pass {pass}: the press of 12 is dead");
        let before = p.app.surface_config.clone();
        // Struck through by its number, also where that is not its index: with the carousel on,
        // knob 4 keeps its place and place 12 is the eleventh.
        let mut on = before.clone();
        assert!(on.switch_carousel("N1"));
        assert_eq!(on.swipe_list("N1", None).map(|l| l.places.iter().position(|n| *n == 11)), Some(Some(10)), "pass {pass}");
        let mut strike = p.app.surface_carousel_wizard.clone().unwrap();
        strike.removed = vec![11];
        let (struck, _) = with_places(&on, &strike).expect("struck through");
        assert_eq!(struck.function_of("n4pro", "N1", "knobpress11", None), None, "pass {pass}: place 12 went");
        assert_eq!(struck.function_of("n4pro", "N1", "knob4", None), Some(RadioFunction::Drive), "pass {pass}: place 5 stays");
        // The drawing's row says the same number as the wizard, not the spot in the list.
        let kept = std::mem::replace(&mut p.app.surface_config, on.clone());
        let chips = p.app.surface_place_chips("N1", None);
        assert_eq!(chips.len(), on.swipe_list("N1", None).map_or(0, |l| l.places.len()), "pass {pass}");
        assert!(chips[10].starts_with("12 "), "pass {pass}: {:?}", chips[10]);
        // A carousel's row numbers its stops by their spot in the list.
        let stops = super::surface_screen::carousel_stop_chips(&["A".to_string(), "B".to_string()]);
        assert_eq!(stops, ["1 A", "2 B"], "pass {pass}");
        // And the row in the panel's window is drawn with those chips.
        let window = include_str!("surface_screen/window.rs").replace("\r\n", "\n");
        let order = &window[window.find("    pub(in crate::ui) fn render_carousel_order(").unwrap()..];
        let order = &order[..order.find("\n    }\n").unwrap()];
        let chips_at = order.find("let stops = super::carousel_stop_chips(&stops);").expect("the row's chips");
        assert_eq!(order.matches("let stops").count(), 2, "pass {pass}: the list and its chips, and nothing in between");
        assert!(order[chips_at..].contains("order_row(ui, can, \"carousel\", serial, &label, &hover, &stops,"), "pass {pass}: drawn with them");
        p.app.surface_config = kept;
        // Struck through, and the list changed before Done: refused, nothing written.
        p.app.surface_carousel_wizard.as_mut().unwrap().removed = vec![11];
        p.app.surface_carousel_wizard_next();
        let mut changed = p.app.surface_config.clone();
        assert!(changed.remove_place("N1", None, 4));
        assert!(changed.remove_place("N1", None, 3));
        p.app.surface_config = changed.clone();
        p.app.surface_carousel_wizard_done();
        assert!(p.app.surface_carousel_wizard.as_ref().is_some_and(|w| w.note == rust_i18n::t!("screen_wizard_refused")), "pass {pass}: refused, it says so");
        assert_eq!(p.app.surface_config, changed, "pass {pass}: nothing written");
        p.app.surface_config = before.clone();
        // The dead press to its zone.
        {
            let w = p.app.surface_carousel_wizard.as_mut().unwrap();
            w.removed.clear();
            w.to_strip = vec![11];
        }
        p.app.surface_carousel_wizard_done();
        assert!(p.app.surface_carousel_wizard.is_none(), "pass {pass}: done");
        let of = |p: &Panel, c: &str| p.app.surface_config.function_of("n4pro", "N1", c, None);
        assert_eq!((of(&p, "strip11"), of(&p, "knobpress11")), (Some(RadioFunction::NrToggle), None), "pass {pass}: on its zone");
        p.app.surface_config = before;
        p.app.save_surface_config();
    }
}

/// Done or Remove that asks first (it would take a layer its last way in) keeps the wizard until the
/// answer makes the change: Cancel on the question leaves the wizard at Done with its answers and the
/// file as it was, the change made closes it (with the stranded layers too when so answered), and the
/// wizard cancelled while the question waits takes the question with it. Its buttons but Cancel wait
/// meanwhile. Twice.
#[test]
fn the_wizard_waits_for_the_question_of_its_done() {
    use super::surface_screen::wizard::WizardStep;
    use super::surface_screen::CutAnswer;
    let file = settings_file();
    let text = "carousel:masterhub:K1:knob0:off:A,B:show:P1:key5\nready:A\nready:B\nin:B:masterhub:P1:key7:band_up\n";
    let mut p = Panel::new(&file, text);
    for (serial, module) in [("K1", Module::Knob), ("P1", Module::Keypad)] {
        p.app.surface_modules.push((serial.into(), module, true));
    }
    p.app.surface_shown_panel = p.app.surface_panel("K1");
    let start = p.app.surface_config.clone();
    let to_done = |p: &mut Panel| {
        p.app.surface_carousel_wizard_start(Some("K1".into()), false);
        let w = p.app.surface_carousel_wizard.as_mut().unwrap();
        w.layers = vec!["A".into()];
        w.step = WizardStep::Done;
    };
    let carousel = |p: &Panel| p.app.surface_config.carousel_of("K1").map(|c| c.layers.clone());
    let b_kept = |p: &Panel| p.app.surface_config.to_text().contains("in:B:masterhub:P1:key7:band_up");
    for pass in 0..2 {
        // Done strands B, Remove strands A and B: both ask first.
        for action in ["done", "remove"] {
            for way in ["cancel the question", "cancel the wizard", "only the change", "remove too", "no longer holds"] {
                let at = format!("pass {pass}, {action}, {way}");
                to_done(&mut p);
                if action == "done" {
                    p.app.surface_carousel_wizard_done();
                } else {
                    p.app.surface_carousel_wizard_remove();
                }
                assert!(p.app.surface_cut_ask.is_some(), "{at}: asked first");
                assert!(p.app.surface_wizard_waits(), "{at}: the wizard waits");
                assert!(!p.app.surface_can_drop(), "{at}: nothing dragged meanwhile");
                match way {
                    "cancel the question" => {
                        p.app.surface_cut_answer(CutAnswer::Cancel);
                        let w = p.app.surface_carousel_wizard.as_ref().expect("still there");
                        assert!(!p.app.surface_wizard_waits() && w.step == WizardStep::Done && w.layers == ["A"], "{at}: back at Done with its answers");
                        assert_eq!(p.app.surface_config, start, "{at}: the file as it was");
                        p.app.surface_carousel_wizard_cancel("test");
                    }
                    "cancel the wizard" => {
                        p.app.surface_carousel_wizard_cancel("test");
                        assert!(p.app.surface_cut_ask.is_none(), "{at}: the question goes with it");
                        assert_eq!(p.app.surface_config, start, "{at}: the file as it was");
                    }
                    "no longer holds" => {
                        // The file changed under the question: its answer does nothing, and the
                        // wizard is back at Done with its answers.
                        let changed = SurfaceConfig::parse(&format!("{text}in:A:masterhub:P1:key8:band_down\n")).0;
                        p.app.surface_config = changed.clone();
                        p.app.surface_cut_answer(CutAnswer::OnlyTheChange);
                        let w = p.app.surface_carousel_wizard.as_ref().unwrap_or_else(|| panic!("{at}: the wizard stays"));
                        assert!(!p.app.surface_wizard_waits() && w.step == WizardStep::Done && w.layers == ["A"], "{at}: back at Done");
                        assert_eq!(p.app.surface_config, changed, "{at}: nothing made");
                        p.app.surface_carousel_wizard_cancel("test");
                        p.app.surface_config = start.clone();
                        p.app.save_surface_config();
                    }
                    _ => {
                        let too = way == "remove too";
                        p.app.surface_cut_answer(if too { CutAnswer::RemoveToo } else { CutAnswer::OnlyTheChange });
                        assert!(p.app.surface_carousel_wizard.is_none(), "{at}: done");
                        let want = (action == "done").then(|| vec!["A".to_string()]);
                        assert_eq!(carousel(&p), want, "{at}: made");
                        assert_eq!(b_kept(&p), !too, "{at}: B goes only with remove too");
                        p.app.surface_config = start.clone();
                        p.app.save_surface_config();
                    }
                }
                assert!(p.app.surface_cut_ask.is_none(), "{at}");
            }
        }
    }
}

/// The wizard's own buttons but Cancel are off under any question, the tab's as its own, as the
/// buttons that start it are: what is drawn on stands for what a click does. Twice.
#[test]
fn the_wizard_s_buttons_are_off_under_any_question() {
    use super::surface_screen::wizard::WizardStep;
    use super::surface_screen::WindowCut;
    let src = include_str!("surface_screen/wizard.rs").replace("\r\n", "\n");
    let row = &src[src.find("    pub(in crate::ui) fn render_carousel_wizard(").unwrap()..];
    let row = &row[..row.find("\n    }\n").unwrap()];
    assert!(row.contains("let free = self.surface_wizard_free();"), "the row asks what Done and Remove ask");
    assert!(!row.contains("surface_wizard_waits"), "not only its own question");
    // And every button of the row but Cancel is drawn on that: no button drawn on another way.
    assert_eq!(row.matches("add_enabled(free, ").count(), 4, "Back, Done, Remove and Next are each drawn on free");
    assert_eq!(row.matches("add_enabled(").count(), 4, "nothing in the row is drawn enabled another way");
    assert_eq!(row.matches("ui.button(").count(), 1, "only Cancel is always on");
    assert_eq!(row.matches(".clicked()").count(), 5, "and the row has no other button");
    assert_eq!(row.matches("let free").count(), 1, "one answer, and the buttons use that one");
    let file = settings_file();
    let text = "carousel:masterhub:K1:knob0:off:A,B:show:P1:key5\nready:A\nready:B\nin:B:masterhub:P1:key7:band_up\n";
    let mut p = Panel::new(&file, text);
    for (serial, module) in [("K1", Module::Knob), ("P1", Module::Keypad)] {
        p.app.surface_modules.push((serial.into(), module, true));
    }
    p.app.surface_shown_panel = p.app.surface_panel("K1");
    let start = p.app.surface_config.clone();
    for pass in 0..2 {
        p.app.surface_carousel_wizard_start(Some("K1".into()), false);
        let w = p.app.surface_carousel_wizard.as_mut().expect("runs");
        w.layers = vec!["A".into()];
        w.step = WizardStep::Done;
        assert!(p.app.surface_wizard_free(), "pass {pass}: no question, on");
        p.app.surface_window_cut(WindowCut::Carousel { serial: "K1".into(), knob: None, list: Vec::new() });
        assert!(!p.app.surface_wizard_free(), "pass {pass}: the tab's question, off");
        p.app.surface_carousel_wizard_done();
        assert_eq!(p.app.surface_config, start, "pass {pass}: and a click would do nothing");
        // Back and Next neither: the question's answer comes first, also on a way that is not the
        // drawn button.
        p.app.surface_carousel_wizard_back();
        assert_eq!(p.app.surface_carousel_wizard.as_ref().map(|w| w.step), Some(WizardStep::Done), "pass {pass}: Back stays where it is");
        // Next on a question that is answered, where it would go on.
        p.app.surface_carousel_wizard.as_mut().expect("runs").step = WizardStep::Layers;
        p.app.surface_carousel_wizard_next();
        assert_eq!(p.app.surface_carousel_wizard.as_ref().map(|w| w.step), Some(WizardStep::Layers), "pass {pass}: Next stays where it is");
        p.app.surface_carousel_wizard.as_mut().expect("runs").step = WizardStep::Done;
        p.app.surface_cut_ask = None;
        p.app.surface_carousel_wizard_done();
        assert!(p.app.surface_wizard_waits() && !p.app.surface_wizard_free(), "pass {pass}: its own question, off");
        p.app.surface_carousel_wizard_cancel("test");
        assert_eq!(p.app.surface_config, start, "pass {pass}");
    }
}

/// The carousel wizard stops when its own module goes, as learning on a module does, and the file
/// is as it was; another module going leaves it. For a carousel it changes, and for a new one on
/// the module the user chose. Twice, with the module back between.
#[test]
fn the_carousel_wizard_stops_when_its_module_goes() {
    use super::surface_screen::wizard::WizardStep;
    use sdr_remote_logic::panel_frame::{event, PanelEvent};
    let file = settings_file();
    let text = "carousel:masterhub:K1:knob0:off:A,B:show:P1:key5\nready:A\nready:B\n";
    let mut p = Panel::new(&file, text);
    let start = p.app.surface_config.clone();
    for pass in 0..2 {
        for (serial, module) in [("K1", Module::Knob), ("P1", Module::Keypad), ("R1", Module::Roller)] {
            event(&mut p.app, PanelEvent::Appeared { serial: serial.into(), module, software_ok: true });
        }
        p.app.surface_shown_panel = p.app.surface_panel("K1");
        p.app.surface_carousel_wizard_start(Some("K1".into()), false);
        let w = p.app.surface_carousel_wizard.as_mut().expect("runs");
        assert_eq!(w.module.as_deref(), Some("K1"), "pass {pass}: its module");
        w.layers = vec!["X".into()];
        w.step = WizardStep::Done;
        event(&mut p.app, PanelEvent::Gone { serial: "R1".into() });
        assert!(p.app.surface_carousel_wizard.is_some(), "pass {pass}: another module gone, it runs");
        event(&mut p.app, PanelEvent::Gone { serial: "K1".into() });
        assert!(p.app.surface_carousel_wizard.is_none(), "pass {pass}: its module gone, it stopped");
        assert_eq!(p.app.surface_config, start, "pass {pass}: and nothing went into the file");
        // Changing K1's carousel with no module chosen: a state the screen does not make today
        // (no choice of kind while changing), set by hand so that the module it changes stops it.
        for (serial, module) in [("K1", Module::Knob), ("R1", Module::Roller)] {
            event(&mut p.app, PanelEvent::Appeared { serial: serial.into(), module, software_ok: true });
        }
        p.app.surface_carousel_wizard_start(Some("K1".into()), false);
        let w = p.app.surface_carousel_wizard.as_mut().expect("runs again");
        w.module = None;
        w.knob = None;
        w.step = WizardStep::Kind;
        event(&mut p.app, PanelEvent::Gone { serial: "R1".into() });
        assert!(p.app.surface_carousel_wizard.is_some(), "pass {pass}: no module chosen, another gone, it runs");
        event(&mut p.app, PanelEvent::Gone { serial: "K1".into() });
        assert!(p.app.surface_carousel_wizard.is_none(), "pass {pass}: the module it changes gone, it stopped");
        assert_eq!(p.app.surface_config, start, "pass {pass}: and nothing went into the file");
        // A new carousel on the module the user chose: it stops when that module goes.
        for (serial, module) in [("K1", Module::Knob), ("R1", Module::Roller)] {
            event(&mut p.app, PanelEvent::Appeared { serial: serial.into(), module, software_ok: true });
        }
        p.app.surface_carousel_wizard_start(None, false);
        let w = p.app.surface_carousel_wizard.as_mut().expect("a new one runs");
        assert_eq!((w.module.as_deref(), w.changing.as_deref()), (None, None), "pass {pass}: nothing chosen yet");
        (w.module, w.knob) = (Some("K1".into()), Some("knob1".into()));
        event(&mut p.app, PanelEvent::Gone { serial: "R1".into() });
        assert!(p.app.surface_carousel_wizard.is_some(), "pass {pass}: a new one, another module gone, it runs");
        event(&mut p.app, PanelEvent::Gone { serial: "K1".into() });
        assert!(p.app.surface_carousel_wizard.is_none(), "pass {pass}: a new one, its chosen module gone, it stopped");
        assert_eq!(p.app.surface_config, start, "pass {pass}: and nothing went into the file");
        event(&mut p.app, PanelEvent::Gone { serial: "P1".into() });
    }
}

/// A change in the panel window while the wizard waits on the question of its Done neither takes the wizard
/// nor its answers: one that strands nothing is made and the wizard is back at Done; one that asks
/// puts its own question there, which is not the wizard's to answer or to cancel, and whose answer
/// leaves the wizard. Done again then
/// makes the wizard's change, as its summary says. Twice.
#[test]
fn a_change_in_the_window_while_the_wizard_waits_leaves_the_wizard() {
    use super::surface_screen::wizard::WizardStep;
    use super::surface_screen::{CutAnswer, WindowCut};
    let file = settings_file();
    let text = "carousel:masterhub:K1:knob0:off:A,B:show:P1:key5\nready:A\nready:B\nin:B:masterhub:P1:key7:band_up\n";
    let mut p = Panel::new(&file, text);
    for (serial, module) in [("K1", Module::Knob), ("P1", Module::Keypad)] {
        p.app.surface_modules.push((serial.into(), module, true));
    }
    p.app.surface_shown_panel = p.app.surface_panel("K1");
    let start = p.app.surface_config.clone();
    let layers = |p: &Panel| p.app.surface_config.carousel_of("K1").map(|c| (c.knob.clone(), c.layers.clone()));
    let ab = vec!["A".to_string(), "B".to_string()];
    for pass in 0..2 {
        for way in ["strands nothing", "asks", "asks, answered"] {
            let at = format!("pass {pass}, {way}");
            p.app.surface_carousel_wizard_start(Some("K1".into()), false);
            let w = p.app.surface_carousel_wizard.as_mut().expect("runs");
            w.layers = vec!["A".into()];
            w.step = WizardStep::Done;
            p.app.surface_carousel_wizard_done();
            assert!(p.app.surface_cut_ask.is_some(), "{at}: the wizard asks first");
            let other = match way {
                "strands nothing" => WindowCut::Carousel { serial: "K1".into(), knob: Some("knob1".into()), list: ab.clone() },
                _ => WindowCut::Carousel { serial: "K1".into(), knob: None, list: Vec::new() },
            };
            p.app.surface_window_cut(other);
            let w = p.app.surface_carousel_wizard.as_ref().unwrap_or_else(|| panic!("{at}: the wizard is still there"));
            assert!(!p.app.surface_wizard_waits(), "{at}: no longer waits");
            assert!(w.step == WizardStep::Done && w.layers == ["A"], "{at}: at Done with its answers");
            if way == "strands nothing" {
                assert_eq!(layers(&p), Some(("knob1".to_string(), ab.clone())), "{at}: the tab's change made, the wizard's not");
                assert!(p.app.surface_cut_ask.is_none(), "{at}");
            } else {
                assert_eq!(p.app.surface_config, start, "{at}: nothing written");
                assert!(p.app.surface_cut_ask.as_ref().is_some_and(|a| matches!(a.cut, WindowCut::Carousel { knob: None, .. })), "{at}: the tab's question");
                if way == "asks, answered" {
                    // Its answer makes the tab's change and leaves the wizard.
                    p.app.surface_cut_answer(CutAnswer::OnlyTheChange);
                    assert_eq!(layers(&p), None, "{at}: the tab's change made");
                    assert!(p.app.surface_carousel_wizard.is_some() && !p.app.surface_wizard_waits(), "{at}: the wizard stays");
                    p.app.surface_carousel_wizard_cancel("test");
                    p.app.surface_config = start.clone();
                    p.app.save_surface_config();
                    continue;
                }
                // Cancelling the wizard leaves the tab's question; Cancel on it answers it.
                p.app.surface_carousel_wizard_cancel("test");
                assert!(p.app.surface_cut_ask.is_some(), "{at}: the tab's question stays");
                p.app.surface_cut_answer(CutAnswer::Cancel);
                assert_eq!(p.app.surface_config, start, "{at}");
                continue;
            }
            // Done again: the wizard's own question, its answer makes the change and ends it.
            p.app.surface_carousel_wizard_done();
            assert!(p.app.surface_cut_ask.is_some(), "{at}: asked again");
            p.app.surface_cut_answer(CutAnswer::OnlyTheChange);
            assert!(p.app.surface_carousel_wizard.is_none(), "{at}: done");
            // What its summary says, its knob too.
            assert_eq!(layers(&p), Some(("knob0".to_string(), vec!["A".to_string()])), "{at}: the wizard's change made");
            p.app.surface_config = start.clone();
            p.app.save_surface_config();
        }
    }
}

/// A question of the window still open is not the wizard's: the wizard does not start under it, and
/// one that runs anyway (started before the question came) neither writes nor takes it as its own,
/// by Done or by Remove; cancelling the wizard leaves it. Twice.
#[test]
fn the_wizard_does_not_answer_a_question_of_the_tab() {
    use super::surface_screen::wizard::WizardStep;
    use super::surface_screen::{CutAnswer, WindowCut};
    let file = settings_file();
    let text = "carousel:masterhub:K1:knob0:off:A,B:show:P1:key5\nready:A\nready:B\nin:B:masterhub:P1:key7:band_up\n";
    let mut p = Panel::new(&file, text);
    for (serial, module) in [("K1", Module::Knob), ("P1", Module::Keypad)] {
        p.app.surface_modules.push((serial.into(), module, true));
    }
    p.app.surface_shown_panel = p.app.surface_panel("K1");
    let start = p.app.surface_config.clone();
    for pass in 0..2 {
        p.app.surface_window_cut(WindowCut::Carousel { serial: "K1".into(), knob: None, list: Vec::new() });
        assert!(p.app.surface_cut_ask.is_some(), "pass {pass}: the tab asks");
        p.app.surface_carousel_wizard_start(Some("K1".into()), false);
        assert!(p.app.surface_carousel_wizard.is_none(), "pass {pass}: no wizard under the question");
        // One that ran before the question came.
        let ask = p.app.surface_cut_ask.take();
        p.app.surface_carousel_wizard_start(Some("K1".into()), false);
        p.app.surface_cut_ask = ask;
        for way in ["done", "remove", "done again"] {
            let at = format!("pass {pass}, {way}");
            let w = p.app.surface_carousel_wizard.as_mut().expect("runs");
            w.layers = vec!["A".into()];
            w.step = WizardStep::Done;
            if way == "remove" {
                p.app.surface_carousel_wizard_remove();
            } else {
                p.app.surface_carousel_wizard_done();
            }
            assert_eq!(p.app.surface_config, start, "{at}: nothing written");
            assert!(p.app.surface_carousel_wizard.is_some() && !p.app.surface_wizard_waits(), "{at}: not its question");
            assert!(p.app.surface_cut_ask.is_some(), "{at}: the tab's question stays");
        }
        p.app.surface_carousel_wizard_cancel("test");
        assert!(p.app.surface_cut_ask.is_some(), "pass {pass}: the tab's question stays");
        p.app.surface_cut_answer(CutAnswer::Cancel);
        assert!(p.app.surface_cut_ask.is_none(), "pass {pass}");
        assert_eq!(p.app.surface_config, start, "pass {pass}: the file as it was");
    }
}

/// The wizard writes a carousel with the device the tab would (`surface_carousel_device`): with
/// the module gone meanwhile and no carousel of it in the file, Done is refused, not written as a
/// MasterHub's. While it runs nothing is dragged onto or off the drawing, and while it changes the
/// carousel of one module a knob of another is no answer. Twice.
#[test]
fn the_wizard_writes_with_the_tab_s_device_and_holds_the_drawing() {
    use super::surface_screen::wizard::WizardStep;
    let file = settings_file();
    let mut p = Panel::new(&file, "carousel:masterhub:K1:knob0:off:A,B:show:P1:key5\nready:A\nready:B\nmasterhub:P1:key7:band_up\n");
    for (serial, module) in [("K1", Module::Knob), ("K2", Module::Knob), ("P1", Module::Keypad)] {
        p.app.surface_modules.push((serial.into(), module, true));
    }
    p.app.surface_shown_panel = p.app.surface_panel("K1");
    let start = p.app.surface_config.clone();
    for pass in 0..2 {
        // Changing K1: only K1's knobs answer.
        p.app.surface_carousel_wizard_start(Some("K1".into()), false);
        assert_eq!(p.app.surface_carousel_wizard.as_ref().map(|w| w.step), Some(WizardStep::Knob), "pass {pass}");
        assert_eq!(p.app.surface_carousel_wizard_takes("K1", "knob1"), Some(true), "pass {pass}");
        assert_eq!(p.app.surface_carousel_wizard_takes("K2", "knob1"), Some(false), "pass {pass}: another module's knob");
        assert!(!p.app.surface_can_drop(), "pass {pass}");
        assert!(!p.app.surface_take_off("P1", "key7"), "pass {pass}: nothing dragged off");
        assert_eq!(p.app.surface_learn_note, rust_i18n::t!("screen_drop_busy"), "pass {pass}");
        p.app.surface_learn_note.clear();
        p.app.surface_carousel_wizard_cancel("test");
        // Adding on K2, which then goes.
        p.app.surface_carousel_wizard_start(None, false);
        {
            let w = p.app.surface_carousel_wizard.as_mut().unwrap();
            (w.module, w.knob, w.layers, w.step) = (Some("K2".into()), Some("knob0".into()), vec!["A".into()], WizardStep::Done);
        }
        p.app.surface_modules.retain(|m| m.0 != "K2");
        p.app.surface_carousel_wizard_done();
        assert!(p.app.surface_carousel_wizard.as_ref().is_some_and(|w| w.note == rust_i18n::t!("screen_wizard_refused")), "pass {pass}: refused");
        assert_eq!(p.app.surface_config, start, "pass {pass}: nothing written");
        p.app.surface_carousel_wizard_cancel("test");
        p.app.surface_modules.push(("K2".into(), Module::Knob, true));
    }
}

/// The zone of a place of a swipe list with a press on the knob and nothing of its own shows that
/// press and its state, as a key does, also on a knob the list goes over; in a layer without a list
/// a knob's zone is as it was. Twice.
#[test]
fn a_zone_shows_the_press_of_its_place() {
    use sdr_remote_logic::panel_look::PanelView;
    let file = settings_file();
    let mut p = Panel::new(&file, "n4pro:N1:knobpress5:nr_toggle\ninverse:N1:knobpress5:MUTE\nn4pro:N1:knob4:drive\nn4pro:N1:knobpress1:anf_toggle\nin:T:n4pro:N1:knobpress2:anf_toggle\nn4pro:N1:strip6:rx1_meter\n");
    p.app.surface_modules.push(("N1".into(), Module::N4Pro, true));
    p.app.nr_level = 0;
    let title = |p: &Panel, zone: &str, layer: Option<&str>| PanelView::screen_content_at(&p.app, "N1", zone, layer).title;
    for pass in 0..2 {
        // With its state, as its key would: NR off shows the press's own text for off, NR on the key.
        for on in [false, true] {
            p.app.nr_level = u8::from(on).into();
            assert_eq!(p.app.is_on(RadioFunction::NrToggle), Some(on), "pass {pass}");
            let zone = PanelView::screen_content_at(&p.app, "N1", "strip5", None);
            let mut key = p.app.key_content(RadioFunction::NrToggle);
            if !on {
                assert_ne!(zone, key, "pass {pass}: not the plain key, its inverse text over it");
                p.app.inverse_look(&mut key, "MUTE");
            }
            assert_eq!(zone, key, "pass {pass}, NR on {on}: the press of place 6, with its state");
        }
        p.app.nr_level = 0;
        assert_eq!(title(&p, "strip1", None), p.app.key_content(RadioFunction::AnfToggle).title, "pass {pass}: knob 2, a place of the list");
        assert!(!title(&p, "strip5", None).is_empty(), "pass {pass}");
        assert_eq!(title(&p, "strip2", Some("T")), "", "pass {pass}: no list in T, the zone as it was");
        // What a place is said to do, in the wizard and the list's row: its zone too.
        let names = p.app.radio_names();
        assert_eq!(p.app.surface_place_text("N1", None, 6), Some(names.label(RadioFunction::Rx1Meter.label())), "pass {pass}: only its zone");
        assert_eq!(p.app.surface_place_text("N1", None, 5), Some(names.label(RadioFunction::NrToggle.label())), "pass {pass}");
        assert_eq!(p.app.surface_place_text("N1", None, 7), None, "pass {pass}: nothing");
        p.frame();
    }
}

/// A PTT or the TUNE learned on the screen of a group's member is refused, and the note says why.
/// Twice.
#[test]
fn a_ptt_or_tune_learned_on_a_member_s_screen_says_why() {
    let file = settings_file();
    let mut p = Panel::new(&file, "group:Volume:P1:key2\nmember:Volume:K1:knob0:P1:key4:drive\n");
    for pass in 0..2 {
        for f in [RadioFunction::Ptt, RadioFunction::TuneToggle] {
            p.app.surface_learning = true;
            p.app.surface_learn_action = f;
            p.app.surface_window.shown = true;
            p.app.surface_learn_note.clear();
            p.input("P1", "key4", InputValue::Press(true));
            assert_eq!(p.app.surface_learn_note, rust_i18n::t!("screen_ptt_on_member_screen").to_string(), "pass {pass} {f:?}");
            assert!(p.app.surface_config.mappings.is_empty(), "pass {pass} {f:?}: not put there");
            p.app.surface_learning = false;
            p.input("P1", "key4", InputValue::Press(false));
        }
    }
}

/// A place of a swipe list dragged so that a TUNE would land on a member's screen does not move,
/// and the note says why; dragged out of its row the same. The file stays as it was. Twice.
#[test]
fn a_place_dragged_onto_a_member_s_screen_says_why() {
    let file = settings_file();
    let text = "in:L:n4pro:N4:knob1:drive\nin:L:n4pro:N4:knob2:tx_gain\nin:L:n4pro:N4:knob3:nr_level\n\
                in:L:n4pro:N4:strip2:tune_toggle\nin:L:n4pro:N4:knob5:master_volume\n\
                group:G:P1:key2\nmember:G:N4:knob0:N4:strip1:rx1_volume\nready:L\n";
    let mut p = Panel::new(&file, text);
    p.app.surface_modules.push(("N4".into(), Module::N4Pro, true));
    let panel = p.app.surface_panel("N4");
    p.app.surface_shown_panel = panel.clone();
    p.app.surface_set_layer(&panel, Some("L".into()), "");
    assert_eq!(p.app.surface_layer_of("N4").as_deref(), Some("L"));
    let before = p.app.surface_config.clone();
    for pass in 0..2 {
        for remove in [false, true] {
            p.app.surface_learn_note.clear();
            if remove {
                p.app.surface_remove_place("N4", 1);
            } else {
                p.app.surface_move_place("N4", 2, 1);
            }
            assert_eq!(p.app.surface_learn_note, rust_i18n::t!("screen_place_onto_member_screen").to_string(), "pass {pass} {remove}");
            assert_eq!(p.app.surface_config, before, "pass {pass} {remove}: nothing changed");
        }
    }
}

/// The group wizard makes a group one question at a time, by clicks in the drawing and by the panel
/// itself: its name, its key, its members (a knob turned, then its screen pressed). A press while it
/// runs switches nothing and sends nothing; nothing is in the file before Done. Change keeps the
/// name and starts with what the group has; Member + starts at the members; Remove asks first and
/// takes the whole group. Cancel, closing the window and another layer change nothing. Twice.
#[test]
fn the_group_wizard_makes_changes_and_removes_a_group() {
    use super::surface_screen::group_wizard::GroupStep;
    let file = settings_file();
    let mut p = Panel::new(&file, "masterhub:P1:key1:ptt\n");
    p.app.surface_shown_panel = p.app.surface_panel("P1");
    let step = |p: &Panel| p.app.surface_group_wizard.as_ref().map(|w| w.step);
    let note = |p: &Panel| p.app.surface_group_wizard.as_ref().map(|w| w.note.clone()).unwrap_or_default();
    // The wizard lives in the drawing: each input comes with the drawing drawn.
    let press = |p: &mut Panel, serial: &str, control: &str| {
        for down in [true, false] {
            p.app.surface_window.shown = true;
            p.input(serial, control, InputValue::Press(down));
        }
    };
    let turn = |p: &mut Panel, control: &str, steps: i8| {
        p.app.surface_window.shown = true;
        p.input("K1", control, InputValue::Relative(steps));
    };
    for pass in 0..2 {
        p.app.surface_group_wizard_start(None, false);
        carousel_wizard_frame(&mut p);
        assert_eq!(step(&p), Some(GroupStep::Name), "pass {pass}");
        p.app.surface_group_wizard_next();
        assert_eq!(step(&p), Some(GroupStep::Name), "pass {pass}: no name, not on");
        p.app.surface_group_wizard.as_mut().unwrap().name = " Vol ".into();
        p.app.surface_group_wizard_next();
        assert_eq!((step(&p), p.app.surface_group_wizard.as_ref().unwrap().name.as_str()), (Some(GroupStep::Key), "Vol"), "pass {pass}");
        p.app.surface_group_wizard_next();
        assert_eq!(step(&p), Some(GroupStep::Key), "pass {pass}: no key, not on");
        // A press on the panel is the key, and does not switch or transmit.
        p.sent();
        press(&mut p, "P1", "key1");
        assert!(p.sent().is_empty(), "pass {pass}: the press did nothing else");
        assert_eq!(p.app.surface_group_wizard.as_ref().unwrap().key, Some(("P1".into(), "key1".into())), "pass {pass}");
        p.app.surface_window_click("P1", "key2");
        assert_eq!(p.app.surface_group_wizard.as_ref().unwrap().key, Some(("P1".into(), "key2".into())), "pass {pass}: a click chose again");
        p.app.surface_group_wizard_next();
        assert_eq!(step(&p), Some(GroupStep::Members), "pass {pass}");
        // A second start (a group's Member +) does not throw away what this one has.
        p.app.surface_group_wizard_start(Some("Other".into()), true);
        assert_eq!((step(&p), p.app.surface_group_wizard.as_ref().unwrap().name.as_str()), (Some(GroupStep::Members), "Vol"), "pass {pass}: one wizard at a time");
        // A screen before a knob says why; a knob turned, then a screen pressed, is a member.
        p.app.surface_group_wizard.as_mut().unwrap().function = RadioFunction::VfoAVolume;
        press(&mut p, "P1", "key5");
        assert!(!note(&p).is_empty() && p.app.surface_group_wizard.as_ref().unwrap().members.is_empty(), "pass {pass}");
        turn(&mut p, "knob0", 1);
        press(&mut p, "P1", "key5");
        p.app.surface_window_click("K1", "knob1");
        p.app.surface_group_wizard.as_mut().unwrap().function = RadioFunction::VfoBVolume;
        p.app.surface_window_click("P1", "key6");
        let w = p.app.surface_group_wizard.clone().unwrap();
        assert_eq!(w.members.iter().map(|m| (m.knob.as_str(), m.screen.as_str(), m.function)).collect::<Vec<_>>(), [("knob0", "key5", RadioFunction::VfoAVolume), ("knob1", "key6", RadioFunction::VfoBVolume)], "pass {pass}");
        p.app.surface_group_wizard_next();
        assert_eq!(step(&p), Some(GroupStep::Done), "pass {pass}");
        assert!(p.app.surface_config.group_named("Vol").is_none(), "pass {pass}: nothing in the file before Done");
        p.app.surface_group_wizard_done();
        assert!(p.app.surface_group_wizard.is_none(), "pass {pass}");
        let g = p.app.surface_config.group_named("Vol").cloned().expect("the group");
        assert_eq!((g.keys.len(), g.keys[0].control.as_str(), g.members.len()), (1, "key2", 2), "pass {pass}");
        assert!(p.app.surface_config.mappings.iter().any(|m| m.control == "key1"), "pass {pass}: the key first pressed keeps its function");
        // Change: the name kept, the key and the members as they are; one member off.
        p.app.surface_group_wizard_start(Some("Vol".into()), false);
        carousel_wizard_frame(&mut p);
        let w = p.app.surface_group_wizard.clone().unwrap();
        assert_eq!((w.step, w.key.clone(), w.members.len()), (GroupStep::Key, Some(("P1".into(), "key2".into())), 2), "pass {pass}");
        p.app.surface_group_wizard_next();
        p.app.surface_group_wizard.as_mut().unwrap().members.remove(1);
        p.app.surface_group_wizard_next();
        p.app.surface_group_wizard_done();
        assert_eq!(p.app.surface_config.group_named("Vol").map(|g| g.members.len()), Some(1), "pass {pass}");
        // Member +: at the members; the other ways out change nothing.
        let before = p.app.surface_config.clone();
        for out in ["cancel", "window", "layer"] {
            p.app.surface_group_wizard_start(Some("Vol".into()), true);
            carousel_wizard_frame(&mut p);
            assert_eq!(step(&p), Some(GroupStep::Members), "pass {pass} {out}");
            p.app.surface_group_wizard.as_mut().unwrap().function = RadioFunction::VfoBVolume;
            turn(&mut p, "knob1", 1);
            press(&mut p, "P1", "key6");
            assert_eq!(p.app.surface_group_wizard.as_ref().unwrap().members.len(), 2, "pass {pass} {out}");
            match out {
                "cancel" => p.app.surface_group_wizard_cancel("cancelled"),
                "window" => p.frame(),
                _ => {
                    p.app.surface_set_layer(&p.app.surface_shown_panel.clone(), Some("A".into()), "");
                    carousel_wizard_frame(&mut p);
                }
            }
            assert!(p.app.surface_group_wizard.is_none(), "pass {pass} {out}: stopped");
            assert_eq!(p.app.surface_config, before, "pass {pass} {out}: nothing changed");
            p.app.surface_set_layer(&p.app.surface_shown_panel.clone(), None, "");
        }
        // Remove: the whole group.
        p.app.surface_remove_group("Vol");
        assert!(p.app.surface_config.group_named("Vol").is_none(), "pass {pass}");
    }
}

/// The wizard's file is made through the file's own rules: a key the file refuses refuses Done, and
/// the members it has are replaced, not added to.
#[test]
fn the_group_wizard_makes_the_file_through_its_own_rules() {
    use super::surface_screen::group_wizard::{with_group, GroupStep, GroupWizard};
    use sdr_remote_surface::mapping::{Member, SurfaceConfig};
    let (c, _) = SurfaceConfig::parse("group:Vol:P1:key1\nmember:Vol:K1:knob0:P1:key5:rx1_volume\nlayerkey:P1:key0:menu\nready:menu\n");
    let member = |knob: &str, screen: &str| Member { knob_module: "K1".into(), knob: knob.into(), screen_module: "P1".into(), screen: screen.into(), function: RadioFunction::VfoBVolume };
    let mut w = GroupWizard { panel: String::new(), layer: None, changing: Some("Vol".into()), step: GroupStep::Done, name: "Vol".into(), key: Some(("P1".into(), "key1".into())), members: vec![member("knob1", "key6")], knob: None, function: RadioFunction::VfoBVolume, note: String::new() };
    let after = with_group(&c, &w).unwrap();
    let g = after.group_named("Vol").unwrap();
    assert_eq!(g.members.iter().map(|m| m.knob.as_str()).collect::<Vec<_>>(), ["knob1"], "replaced");
    w.key = None;
    assert_eq!(with_group(&c, &w), Err("screen_group_wizard_no_key"));
    // On a layer's key it takes that key's place, as the tab's learning does; Done then asks
    // first when that was the layer's last way in (`WindowCut::Learned`).
    w.key = Some(("P1".into(), "key0".into()));
    assert!(with_group(&c, &w).unwrap().layer_keys.is_empty(), "the layer's key");
    w.key = Some(("P1".into(), "key1".into()));
    w.members = vec![Member { function: RadioFunction::Ptt, ..member("knob1", "key6") }];
    assert_eq!(with_group(&c, &w), Err("screen_member_refused"), "a function a knob does not take");
}

/// A layer's way back is learned in the drawing too: a click on a key there is its press, and a
/// second learning on the same layer chooses again. Twice.
#[test]
fn the_way_back_is_learned_by_a_click_in_the_drawing() {
    let file = settings_file();
    let mut p = Panel::new(&file, "layerkey:P1:key0:menu\nready:menu\n");
    p.app.surface_shown_panel = p.app.surface_panel("P1");
    for (pass, key) in [(0, "key4"), (1, "key5")] {
        p.app.surface_learning_back = Some("menu".into());
        carousel_wizard_frame(&mut p);
        assert!(p.app.surface_learning_back.is_some(), "pass {pass}: kept while the drawing is drawn");
        p.app.surface_window_click("P1", key);
        assert!(p.app.surface_learning_back.is_none(), "pass {pass}");
        let back = p.app.surface_config.back_key("menu", &|_| true).map(|b| b.control.clone());
        assert_eq!(back.as_deref(), Some(key), "pass {pass}");
    }
}

/// The drawing's code calls what was on the tab: the swap row at the base, the groups (or their
/// wizard), the assignments of the layer that is on, and learning on the panel itself; the
/// assignments wait while a wizard or a learning runs. The MIDI tab calls none of them since build
/// 175: only the way to the window. Read in the code, not drawn: a window does not open in a test.
#[test]
fn the_drawing_s_code_calls_the_tab_s_own_rows() {
    let src = include_str!("surface_screen/window.rs");
    let drawing = &src[src.find("fn render_surface_drawing(").unwrap()..];
    let drawing = &drawing[..drawing.find("\n    }\n").unwrap()];
    // A call that is commented out does not count, also after code on its line (`/* */` does).
    let drawing = sdr_remote_core::source_text::without_line_comments(&drawing);
    for call in ["self.render_swap_row(ui);", "self.render_mapping_blocks(ui, &shown_panel, &block)", "self.render_layer_key_learning(ui);", "self.render_learn_on_the_panel(ui);", "self.render_cut_ask(ui);"] {
        assert_eq!(drawing.matches(call).count(), 1, "{call}");
    }
    assert_eq!(drawing.matches("self.render_groups(ui, &shown_panel);").count(), 2, "the groups, or their wizard");
    assert!(drawing.contains("let free = !self.surface_window_busy();"));
    assert_eq!(drawing.matches("ui.add_enabled_ui(free, |ui| self.render_mapping_blocks(ui, &shown_panel, &block));").count(), 1, "its buttons wait while the window is busy");
    let tab = sdr_remote_core::source_text::production_code(include_str!("surface_screen.rs"));
    let section = &tab[tab.find("fn render_surface_section(").unwrap()..];
    let section = &section[..section.find("\n    }\n").unwrap()];
    for call in ["render_swap_row", "render_mapping_blocks", "render_layer_key_learning", "render_learn_on_the_panel", "render_surface_settings", "render_surface_panel_tabs", "render_carousel_setup", "render_layer_setup", "render_cut_ask", "render_new_layer"] {
        assert_eq!(section.matches(call).count(), 0, "{call} not on the tab");
    }
    assert_eq!(tab.matches("self.render_learn_on_the_panel(ui);").count(), 0, "learning on the panel only in the drawing");
    assert_eq!(tab.matches("render_mapping_blocks(").count(), 1, "its definition only");
}
