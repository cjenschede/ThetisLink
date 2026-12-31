// SPDX-License-Identifier: GPL-2.0-or-later
//! The noise reduction steps of the radio software behind the server: how many there are, what
//! they are called and which one comes next. Thetis has off and NR1 to NR4; hpsdr-rs has off, NR,
//! NR2 and NNR, under the same numbers on TCI, with 3 and 4 both NNR. Every button, key and knob
//! takes it from here, on the desktop, on a panel and in the app.

/// The highest step there is.
fn last(hpsdr_rs: bool) -> u8 {
    if hpsdr_rs { 3 } else { 4 }
}

/// The step itself: a level above the last is the last (4 on hpsdr-rs is NNR).
fn step(level: u8, hpsdr_rs: bool) -> u8 {
    level.min(last(hpsdr_rs))
}

/// What the button says. Off it has the plain name and is not lit.
pub fn button_text(level: u8, hpsdr_rs: bool) -> &'static str {
    match (step(level, hpsdr_rs), hpsdr_rs) {
        (0, _) | (1, true) => "NR",
        (1, false) => "NR1",
        (2, _) => "NR2",
        (_, true) => "NNR",
        (3, false) => "NR3",
        (_, false) => "NR4",
    }
}

/// What a key or a screen of a panel says: off in words, the names of hpsdr-rs, and "NR 2" for
/// Thetis.
pub fn value_text(level: u8, hpsdr_rs: bool) -> String {
    match (step(level, hpsdr_rs), hpsdr_rs) {
        (0, _) => "NR off".to_string(),
        (_, true) => button_text(level, true).to_string(),
        (n, false) => format!("NR {n}"),
    }
}

/// The step after this one, round to off: a press.
pub fn next(level: u8, hpsdr_rs: bool) -> u8 {
    let now = step(level, hpsdr_rs);
    if now == last(hpsdr_rs) { 0 } else { now + 1 }
}

/// One step up or down without going round: a knob. `None` at the end.
pub fn turned(level: u8, up: bool, hpsdr_rs: bool) -> Option<u8> {
    let now = step(level, hpsdr_rs);
    if up { (now < last(hpsdr_rs)).then(|| now + 1) } else { now.checked_sub(1) }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Twice round with a press, and from end to end with a knob, for both radio softwares.
    #[test]
    fn every_step_has_its_name_and_comes_round() {
        for (hpsdr_rs, names) in [(false, vec!["NR1", "NR2", "NR3", "NR4"]), (true, vec!["NR", "NR2", "NNR"])] {
            let mut level = 0;
            for _ in 0..2 {
                assert_eq!((button_text(level, hpsdr_rs), value_text(level, hpsdr_rs).as_str()), ("NR", "NR off"));
                for name in &names {
                    level = next(level, hpsdr_rs);
                    assert_eq!(button_text(level, hpsdr_rs), *name);
                    assert_eq!(value_text(level, hpsdr_rs), if hpsdr_rs { name.to_string() } else { name.replace("NR", "NR ") });
                }
                level = next(level, hpsdr_rs);
                assert_eq!(level, 0, "round to off");
            }
            for _ in 0..2 {
                while let Some(up) = turned(level, true, hpsdr_rs) {
                    assert_eq!(up, level + 1);
                    level = up;
                }
                assert_eq!(level as usize, names.len());
                while let Some(down) = turned(level, false, hpsdr_rs) {
                    assert_eq!(down, level - 1);
                    level = down;
                }
                assert_eq!(level, 0);
            }
        }
    }

    /// hpsdr-rs reports 4 after a client that knows the steps of Thetis asked for it: NNR, and the
    /// next press or turn really changes something.
    #[test]
    fn four_on_hpsdr_rs_is_nnr() {
        assert_eq!((button_text(4, true), value_text(4, true).as_str()), ("NNR", "NNR"));
        assert_eq!((next(4, true), turned(4, true, true), turned(4, false, true)), (0, None, Some(2)));
        assert_eq!((next(4, false), turned(4, false, false)), (0, Some(3)));
    }

    /// The rows that counted their own steps ask here: every button, key and knob.
    #[test]
    fn nobody_counts_the_steps_himself() {
        let code = |s: &'static str| s.split("#[cfg(test)]\nmod ").next().unwrap().replace("\r\n", "\n");
        let files = [
            ("rx_controls.rs", code(include_str!("../../sdr-remote-client/src/ui/rx_controls.rs")), 4),
            ("update.rs", code(include_str!("../../sdr-remote-client/src/ui/update.rs")), 2),
            ("radio_function.rs", code(include_str!("radio_function.rs")), 4),
            ("radio_state.rs", code(include_str!("radio_state.rs")), 2),
            ("bridge.rs", include_str!("../../sdr-remote-android/src/bridge.rs").to_string(), 2),
        ];
        for (name, text, asked) in &files {
            assert_eq!(text.matches("nr_steps::").count(), *asked, "{name}");
            for own in ["\"NR{}\"", "\"NR {}\"", "nr_level >= 4", "nr_level() + 1", "nr_level() as i32"] {
                assert!(!text.contains(own), "{name}: {own}");
            }
        }
        // The app sends the step it was given, unchanged: its button, and a MIDI key.
        for (name, text, sends) in [
            (
                "RadioControls.kt",
                include_str!("../../sdr-remote-android/android/app/src/main/java/com/sdrremote/ui/components/RadioControls.kt"),
                "onClick = { onControl(CONTROL_NR, nrNext) },",
            ),
            (
                "MainScreen.kt",
                include_str!("../../sdr-remote-android/android/app/src/main/java/com/sdrremote/ui/screens/MainScreen.kt"),
                "viewModel.setControl(0x04, state.nrNext)\n",
            ),
        ] {
            assert_eq!(text.replace('\r', "").matches(sends).count(), 1, "{name}: {sends}");
            assert!(text.contains("nrNext") && !text.contains("\"NR$") && !text.contains("nrLevel >= 4") && !text.contains("nrLevel + 1"), "{name}");
        }
    }
}
