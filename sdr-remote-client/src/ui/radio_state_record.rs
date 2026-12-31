// SPDX-License-Identifier: GPL-2.0-or-later
//! What every radio function shows on a control, recorded: for each function, at rest, with every
//! device connected (each twin, RX1 and RX2, radio 1 and 2, VRX1 and 2, on different values), with
//! one of each pair there, and with every device there but the link to the server gone, its position, whether it is on, its text, whether it is available,
//! its value at three positions, its S-meter and whether its Amplitec position is in use. The
//! record is kept next to this file; a change in what a key shows is a difference against it.
//! Run with `THETISLINK_RECORD=1` to write it anew after a change that is meant.

use super::radio_function_record::live;
use super::SdrRemoteApp;
use sdr_remote_logic::radio_state::RadioView;
use sdr_remote_surface::RadioFunction;

const RECORD: &str = include_str!("radio_state_record.txt");


/// One of each pair: the SDR with RX1 only, radio 1 without radio 2, the tuner without the rotor
/// and the SPE without the RF2K-S. What `available` says with part of the station there, so a key
/// that asks the one for the other shows.
fn partial(app: &mut SdrRemoteApp) {
    app.connected = true;
    app.thetis_configured = true;
    app.power_on = true;
    app.rx1_enabled = true;
    app.rx2_present = false;
    app.yaesu_connected = true;
    app.yaesu_enabled = true;
    app.tuner_connected = true;
    app.spe_connected = true;
}

/// Every device there as in `live`, but the link to the server gone: what a key shows of the
/// station when the server no longer answers.
fn live_unlinked(app: &mut SdrRemoteApp) {
    live(app);
    app.connected = false;
}

/// One line per function: what a key of it shows and whether it can be used.
fn line(app: &SdrRemoteApp, f: RadioFunction) -> String {
    let lin: Vec<f32> = [0.0, 0.5, 1.0].iter().map(|&x| app.linear(f, x)).collect();
    format!(
        "pos={:?} on={:?} text={:?} avail={} lin={:?} dbm={:?} in_use={}",
        app.position(f),
        app.is_on(f),
        app.value_text(f),
        app.available(f),
        lin,
        app.channel_dbm(f),
        app.amplitec_in_use(f),
    )
}

fn record() -> String {
    let file = super::radio_function_record::settings_file();
    let mut all = String::from("# SPDX-License-Identifier: GPL-2.0-or-later\n# What every radio function shows, written by radio_state_record.rs.\n");
    for f in RadioFunction::ALL {
        for (name, set) in [("rest", None), ("live", Some(live as fn(&mut SdrRemoteApp))), ("partial", Some(partial as fn(&mut SdrRemoteApp))), ("live unlinked", Some(live_unlinked as fn(&mut SdrRemoteApp)))] {
            let (mut app, _rx) = super::radio_function_record::app(&file);
            if let Some(set) = set {
                set(&mut app);
            }
            all.push_str(&format!("{f:?} {name}: {}\n", line(&app, *f)));
        }
    }
    drop(file);
    all
}

#[test]
fn every_radio_function_shows_what_its_record_says() {
    let all = record();
    if std::env::var_os("THETISLINK_RECORD").is_some() {
        assert!(std::env::var_os("CI").is_none(), "THETISLINK_RECORD is set with CI: the record is not written on a build machine");
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/ui/radio_state_record.txt");
        std::fs::write(&path, &all).expect("write the record");
        eprintln!("THETISLINK_RECORD: the record was written anew to {}, not compared", path.display());
        return;
    }
    let want: Vec<&str> = RECORD.lines().collect();
    let got: Vec<&str> = all.lines().collect();
    let first = want.iter().zip(&got).position(|(w, g)| w != g);
    assert!(
        first.is_none() && want.len() == got.len(),
        "the radio functions show something else than recorded; first difference at line {}:\n  recorded: {:?}\n  now:      {:?}",
        first.map_or(want.len().min(got.len()) + 1, |i| i + 1),
        first.and_then(|i| want.get(i)),
        first.and_then(|i| got.get(i)),
    );
}

/// With every device connected, each twin shows something of its own: a function of RX2,
/// radio 2 or VRX2 that showed the same as its twin of RX1, radio 1 or VRX1 could be reading the
/// twin's field, and the record would not see it. Twins by name: "Radio2 x" and "Radio1 x",
/// "VRX2 x" and "VRX1 x", "RX2 x" and "x" or "RX1 x". A twin that shows nothing at all (a button
/// without a text or state), or both off, is left out.
#[test]
fn each_twin_shows_its_own() {
    let file = super::radio_function_record::settings_file();
    let (mut app, _rx) = super::radio_function_record::app(&file);
    live(&mut app);
    (app.rx2_spectrum_pan, app.rx2_waterfall_contrast) = (0.1, 2.0);
    let by_label = |l: &str| RadioFunction::ALL.iter().copied().find(|f| f.label() == l);
    let mut pairs = Vec::new();
    for f in RadioFunction::ALL {
        let l = f.label();
        let twin = if let Some(rest) = l.strip_prefix("Radio2 ") {
            by_label(&format!("Radio1 {rest}"))
        } else if let Some(rest) = l.strip_prefix("VRX2 ") {
            by_label(&format!("VRX1 {rest}"))
        } else if let Some(rest) = l.strip_prefix("RX2 ") {
            by_label(rest).or_else(|| by_label(&format!("RX1 {rest}")))
        } else {
            None
        };
        if let Some(t) = twin {
            pairs.push((t, *f));
        }
    }
    assert_eq!(pairs.len(), 93, "twins found");
    let shows = |f: RadioFunction| (app.position(f), app.is_on(f), app.value_text(f), app.channel_dbm(f));
    let same: Vec<String> = pairs
        .iter()
        .filter(|(one, two)| {
            let (a, b) = (shows(*one), shows(*two));
            // Both off (a mode key of a mode neither is in) says nothing about which field it reads.
            a == b && a != (None, None, None, None) && a != (None, Some(false), None, None)
        })
        .map(|(one, two)| format!("{one:?} and {two:?}: {:?}", shows(*one)))
        .collect();
    drop(file);
    assert!(same.is_empty(), "twins that show the same with every device connected:\n{}", same.join("\n"));
}

/// What the record has at its empty value in every state: the width beside the zoom of RX1 and
/// RX2, the number of a level key (the level itself, not its bar in steps), the bypass the RF2K-S
/// names in its tuner set-up, and the names of the antennas of both ports.
#[test]
fn a_key_shows_what_only_the_desktop_knows() {
    use RadioFunction::*;
    let file = super::radio_function_record::settings_file();
    let (mut app, _rx) = super::radio_function_record::app(&file);
    live(&mut app);
    let shows = |app: &SdrRemoteApp, f: RadioFunction| app.value_text(f).unwrap_or_default();
    (app.full_spectrum_enabled, app.spectrum_zoom, app.rx2_spectrum_zoom) = (true, 2.0, 4.0);
    (app.full_spectrum_span_hz, app.rx2_full_spectrum_span_hz) = (96_000, 384_000);
    assert_eq!((shows(&app, SpectrumZoom), shows(&app, Rx2SpectrumZoom)), ("2x 48.0 kHz".into(), "4x 96.0 kHz".into()));
    (app.thetis_configured, app.rx1_enabled, app.binaural, app.playback_level) = (true, true, false, 0.333);
    app.surface_levels.clear();
    assert_eq!(shows(&app, Rx1Level), "-10 dB", "-9 dB would be the bar");
    app.rf2k_tuner_mode = 2;
    for (setup, on) in [("AUTO", false), ("BYPASS", true)] {
        app.rf2k_tuner_setup = setup.to_string();
        assert_eq!(app.is_on(Rf2kTunerBypass), Some(on), "{setup}");
    }
    app.amplitec_labels = "a1,a2,a3,a4,a5,a6,b1,b2,b3,b4,b5,b6".to_string();
    assert_eq!((shows(&app, AmplitecA2), shows(&app, AmplitecB5)), ("a2".into(), "b5".into()));
    drop(file);
}
