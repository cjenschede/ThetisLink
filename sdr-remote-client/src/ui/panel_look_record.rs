// SPDX-License-Identifier: GPL-2.0-or-later
//! What the screens of a panel show for every radio function, recorded as it goes to the panel: on a
//! key, on a key with an inverse, over the key of a knob whose press is off, and on the dial at rest
//! and just turned; without pictures, with a picture for every function, and with part of the station
//! there. Then the keys that are not a function (a layer, a swap, a group, a layer being set up, a
//! PTT that transmits). The record is kept next to this file; a change in what a screen shows is a
//! difference against it. Run with `THETISLINK_RECORD=1` to write it anew after a change that is
//! meant.

use super::radio_function_record::{app, live, settings_file, SettingsFile};
use super::SdrRemoteApp;
use sdr_remote_surface::mapping::SurfaceConfig;
use sdr_remote_surface::masterhub::{Module, DEVICE};
use sdr_remote_surface::render::ScreenContent;
use sdr_remote_surface::RadioFunction;

const RECORD: &str = include_str!("panel_look_record.txt");

/// Every field that is drawn; a picture by its name (`set_for_test`).
fn shown(c: &ScreenContent) -> String {
    let ScreenContent { title, value, colour, bar, bar_red_from, frame, icon, icon_off, overlay, value_first, strip, meter } = c;
    let bar = bar.map(|b| format!(" bar={b:.3}")).unwrap_or_default();
    let red = bar_red_from.map(|b| format!(" red={b:.3}")).unwrap_or_default();
    let frame = frame.map(|f| format!(" frame={f:?}")).unwrap_or_default();
    let named = |what: &str, i: &Option<std::sync::Arc<sdr_remote_surface::render::Icon>>| {
        i.as_ref().map(|i| format!(" {what}={}", String::from_utf8_lossy(&i.rgba))).unwrap_or_default()
    };
    let mut marks = named("picture", icon);
    for (on, mark) in [(*icon_off, " off"), (*value_first, " value first")] {
        if on {
            marks.push_str(mark);
        }
    }
    let strip = strip.as_ref().map(|s| format!(" strip={s:?}")).unwrap_or_default();
    // A meter by its receiver, what it shows and what it says: its pictures are the renderer's.
    let meter = meter.as_ref().map(|m| {
        use sdr_remote_surface::screen::ViewKind;
        let kind = match &m.kind {
            ViewKind::Meter(b) => format!("smeter {:?}", b.text),
            ViewKind::Analog(b) => format!("analog {:?}", b.text),
            ViewKind::Spectrum(_) => "spectrum".to_string(),
            ViewKind::Waterfall(_) => "waterfall".to_string(),
            ViewKind::Both(..) => "both".to_string(),
        };
        format!(" meter={}:{kind}{}", m.title, m.note.as_ref().map(|n| format!(" {n:?}")).unwrap_or_default())
    }).unwrap_or_default();
    format!("{title:?}/{value:?} {colour:?}{bar}{red}{frame}{marks}{}{strip}{meter}", named("overlay", overlay))
}

/// A client with a keypad, a knob module, a dial and an S6 on this layout, after one frame.
fn panel(file: &SettingsFile, config: &str, set: &dyn Fn(&mut SdrRemoteApp)) -> SdrRemoteApp {
    let (mut app, _rx) = app(file);
    set(&mut app);
    let (config, unread) = SurfaceConfig::parse(config);
    // Only a function with an on and an off takes an inverse, and a meter only a screen a press
    // reaches (not a knob, not the dial's turn).
    let meter_off_a_screen = |l: &str| l.ends_with("_meter") && (l.contains(":knob0:") || l.contains(":dial:"));
    assert!(unread.iter().all(|l| l == "inverse:P1:key1:OFF" || meter_off_a_screen(l)), "{unread:?}");
    app.surface_config = config;
    app.surface_modules = [("P1", Module::Keypad), ("K1", Module::Knob), ("D1", Module::Dial), ("S1", Module::StreonorS6)].map(|(s, m)| (s.to_string(), m, true)).to_vec();
    app.surface_memory.moved.clear();
    app.process_surface_events(&egui::Context::default());
    app
}

fn at(app: &SdrRemoteApp, serial: &str, screen: u8) -> String {
    app.surface_memory.sent.screens.get(&(serial.to_string(), screen)).map_or("nothing".to_string(), shown)
}

/// The screens of one function: the key, and each other place only where it differs from it.
fn function_line(file: &SettingsFile, f: RadioFunction, set: &dyn Fn(&mut SdrRemoteApp)) -> String {
    let key = f.config_key();
    let config = format!(
        "masterhub:P1:key0:{key}\nmasterhub:P1:key1:{key}\ninverse:P1:key1:OFF\nmasterhub:K1:knob0:{key}\nmasterhub:K1:knobpress0:rx2_toggle\n\
         inverse:K1:knobpress0:MUTE\ndisplay:K1:knob0:P1:key2\nmasterhub:D1:dial:{key}\nstreonor:S1:key0:{key}\n"
    );
    let mut app = panel(file, &config, set);
    let (plain, inverse, knob, dial, s6) = (at(&app, "P1", 0), at(&app, "P1", 1), at(&app, "P1", 2), at(&app, "D1", 0), at(&app, "S1", 0));
    app.surface_memory.moved.insert(("D1".to_string(), "dial".to_string()), std::time::Instant::now());
    app.process_surface_events(&egui::Context::default());
    let turned = at(&app, "D1", 0);
    // Two seconds after the last turn it is as at rest; said only when it is not.
    let before = std::time::Instant::now().checked_sub(std::time::Duration::from_secs(2)).expect("a clock of two seconds");
    app.surface_memory.moved.insert(("D1".to_string(), "dial".to_string()), before);
    app.process_surface_events(&egui::Context::default());
    let rested = at(&app, "D1", 0);
    let mut line = plain.clone();
    if rested != dial {
        line.push_str(&format!(" | rested: {rested}"));
    }
    for (place, look) in [("inverse", inverse), ("knob", knob), ("dial", dial), ("turned", turned), ("s6", s6)] {
        if look != plain {
            line.push_str(&format!(" | {place}: {look}"));
        }
    }
    line
}

/// Part of the station: the SDR with RX1 only, radio 1 without radio 2.
fn partial(app: &mut SdrRemoteApp) {
    live(app);
    app.rx2_present = false;
    app.yaesu2_connected = false;
    app.rotor_connected = false;
    app.rf2k_connected = false;
    app.amplitec_connected = false;
    app.ub_connected = false;
}

fn with_pictures(app: &mut SdrRemoteApp) {
    live(app);
    let names = RadioFunction::ALL.iter().map(|f| f.config_key()).chain(["mute", "off", "audio", "tools", "both"]);
    app.surface_icons.set_for_test(names.map(str::to_string).collect());
}

/// The keys that are not a function: in the base, in a layer that is on, and in one being set up.
fn other_keys(file: &SettingsFile) -> Vec<String> {
    let config = "masterhub:P1:key0:ptt\nlayerkey:P1:key1:Audio\ngroup:Both:P1:key3\n\
                  member:Both:K1:knob0:P1:key4:vfo_a_volume\nmember:Both:K1:knob1:P1:key5:vfo_b_volume\n\
                  layerkey:S1:key1:Tools\nswapkey:S1:key2:menu:side\nready:menu\nready:side\nmasterhub:D1:dialpress:ptt\nin:Audio:masterhub:P1:key5:rx1_audio\nready:Audio\n";
    let mut out = Vec::new();
    for pictures in [false, true] {
        let set: fn(&mut SdrRemoteApp) = if pictures { with_pictures } else { live };
        for (name, change) in [
            ("base", (|_| {}) as fn(&mut SdrRemoteApp)),
            ("group on", |a| {
                let cfg = a.surface_config.clone();
                a.surface_groups_on.toggle(&cfg, "Both");
            }),
            ("layer on", |a| {
                a.surface_layers.insert(DEVICE.to_string(), "Audio".to_string());
            }),
            ("layer set up", |a| {
                a.surface_layers.insert("streonor:S1".to_string(), "Tools".to_string());
            }),
            ("transmitting", |a| {
                a.ptt = true;
                a.smeter_tx = true;
                a.smeter = 42.0;
            }),
            ("swapped page", |a| {
                a.surface_layers.insert("streonor:S1".to_string(), "side".to_string());
            }),
            ("transmitting, its radio gone", |a| {
                partial(a);
                a.thetis_configured = false;
                a.ptt = true;
                a.smeter_tx = true;
                a.smeter = 42.0;
            }),
        ] {
            let mut app = panel(file, config, &set);
            change(&mut app);
            // At the start of a blink, so a key to choose shows what it is.
            app.surface_blink_from = std::time::Instant::now();
            app.process_surface_events(&egui::Context::default());
            let screens: Vec<String> = (0..6).map(|k| at(&app, "P1", k)).chain([at(&app, "D1", 0)]).chain((0..3).map(|k| at(&app, "S1", k))).collect();
            out.push(format!("{name}{}: {}", if pictures { " with pictures" } else { "" }, screens.join(" | ")));
        }
    }
    // The step key of each Amplitec port that came to the antenna of the other: it stays on it.
    let on_the_other = |a: &mut SdrRemoteApp| {
        live(a);
        let (own_a, own_b) = (a.amplitec_switch_a, a.amplitec_switch_b);
        a.amplitec_labels = "a1,a2,a3,a4,a5,a6,b1,b2,b3,b4,b5,b6".to_string();
        a.surface_amplitec_in_use = [Some((own_b, own_a)), Some((own_a, own_b))];
    };
    let app = panel(file, "masterhub:P1:key0:amplitec_a_step\nmasterhub:P1:key1:amplitec_b_step\n", &on_the_other);
    out.push(format!("antenna in use by the other port: {} | {}", at(&app, "P1", 0), at(&app, "P1", 1)));
    out
}

fn record() -> String {
    let file = settings_file();
    let mut all = String::from("# SPDX-License-Identifier: GPL-2.0-or-later\n# What the screens of a panel show, written by panel_look_record.rs.\n");
    for f in RadioFunction::ALL {
        for (name, set) in [("live", live as fn(&mut SdrRemoteApp)), ("pictures", with_pictures), ("partial", partial)] {
            all.push_str(&format!("{f:?} {name}: {}\n", function_line(&file, *f, &set)));
        }
    }
    for line in other_keys(&file) {
        all.push_str(&line);
        all.push('\n');
    }
    all
}

#[test]
fn the_screens_show_what_their_record_says() {
    let all = record();
    if std::env::var_os("THETISLINK_RECORD").is_some() {
        assert!(std::env::var_os("CI").is_none(), "THETISLINK_RECORD is set with CI: the record is not written on a build machine");
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/ui/panel_look_record.txt");
        std::fs::write(&path, &all).expect("write the record");
        eprintln!("THETISLINK_RECORD: the record was written anew to {}, not compared", path.display());
        return;
    }
    let want: Vec<&str> = RECORD.lines().collect();
    let got: Vec<&str> = all.lines().collect();
    let first = want.iter().zip(&got).position(|(w, g)| w != g);
    assert!(
        first.is_none() && want.len() == got.len(),
        "the screens show something else than recorded; first difference at line {}:\n  recorded: {:?}\n  now:      {:?}",
        first.map_or(want.len().min(got.len()) + 1, |i| i + 1),
        first.and_then(|i| want.get(i)),
        first.and_then(|i| got.get(i)),
    );
}
