// SPDX-License-Identifier: GPL-2.0-or-later
//! A PTT on a key of a control surface: what a press and a release of it do to the latches of its
//! transmitter. One place for every front-end with a panel.

use crate::ptt_intent::{Latches, PttIntent, PttSource};
use sdr_remote_surface::mapping::SurfaceConfig;
use sdr_remote_surface::{InputValue, RadioFunction, Transmits};

/// Which keys hold a PTT, by module and control, each with its transmitter: the layer can change
/// under a held key, so its release goes to what it was pressed on and not to what it is by then.
#[derive(Clone, Debug, Default)]
pub struct PttKeys(Vec<(String, String, u8)>);

impl PttKeys {
    /// A key was pressed on the PTT of `target`.
    pub fn hold(&mut self, module: &str, control: &str, target: u8) {
        self.0.push((module.to_string(), control.to_string(), target));
    }

    /// The transmitter this key was pressed on, to let go of: at its release, and at its next press
    /// when that release never came. From then on it holds nothing.
    pub fn take(&mut self, module: &str, control: &str) -> Option<u8> {
        let at = self.0.iter().position(|(m, c, _)| m == module && c == control)?;
        Some(self.0.remove(at).2)
    }

    /// Whether another key was pressed on the PTT of `target` and is still held: the release of a
    /// key that was not pressed on it (it became a PTT under the finger) then stops nothing.
    pub fn held_by_another(&self, module: &str, control: &str, target: u8) -> bool {
        self.0.iter().any(|(m, c, t)| *t == target && !(m == module && c == control))
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// What the carousels took of the panel file when it was seen last, and which controls keyed a
/// transmitter then (`SurfaceConfig::controls_that_key_the_transmitter`): a control a carousel takes
/// no longer does what is on it, so a PTT or a TUNE switched on there could not be switched off
/// from it again.
#[derive(Clone, Debug, Default)]
pub struct CarouselTakes(Option<Look>);

/// One look at the file: what is taken, and which controls key a transmitter.
#[derive(Clone, Debug)]
pub struct Look {
    taken: Vec<(String, String)>,
    keying: Vec<(String, String, Transmits)>,
}

/// What a carousel newly took since the last look: a control with a PTT on it, one with the TUNE.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Took {
    pub ptt: bool,
    pub tune: bool,
}

impl CarouselTakes {
    /// The file as it is now (`Look::of`): what a carousel took since the last look that keyed a
    /// transmitter then. A switch takes the function off as it takes the control, so it is the look
    /// before that knows; every frame is looked at, so there is one. The first look only notes
    /// what is taken.
    pub fn newly_take(&mut self, now: Look) -> Took {
        let mut took = Took::default();
        if let Some(was) = &self.0 {
            for t in now.taken.iter().filter(|t| !was.taken.contains(t)) {
                for (_, _, what) in was.keying.iter().filter(|(m, c, _)| *m == t.0 && *c == t.1) {
                    match what {
                        Transmits::Ptt => took.ptt = true,
                        Transmits::Tune => took.tune = true,
                    }
                }
            }
        }
        self.0 = Some(now);
        took
    }
}

impl Look {
    /// What `config` takes (`SurfaceConfig::taken_by_carousels`) and what keys a transmitter.
    pub fn of(config: &SurfaceConfig) -> Self {
        Self { taken: config.taken_by_carousels(), keying: config.controls_that_key_the_transmitter() }
    }
}

/// What an input on a function goes on to: everything while its equipment is there; without it a
/// PTT still goes on (`surface_ptt_latches` then only releases), any other function only lets go
/// on a release and takes nothing else.
#[derive(Debug, PartialEq)]
pub enum Gate {
    Run,
    Release,
    Drop,
}

/// Whether an input still counts while a screen is there that has none of the controls (the wizard):
/// only the release of a PTT, nothing that starts or sets anything.
pub fn only_lets_go(f: RadioFunction, value: InputValue) -> bool {
    f.ptt_target().is_some() && value == InputValue::Press(false)
}

pub fn gate(available: bool, value: InputValue, ptt: bool) -> Gate {
    match (available, value, ptt) {
        (true, _, _) => Gate::Run,
        (false, InputValue::Press(_), true) => Gate::Run,
        (false, InputValue::Press(false), false) => Gate::Release,
        (false, _, _) => Gate::Drop,
    }
}

/// What a panel key on a PTT does to its transmitter's latches. A press keys it (on toggle it
/// switches it), a release lets go (on toggle it does nothing). When the transmitter is not
/// there (`available` false) a press only releases what the panel holds, so on toggle the press
/// that would switch it off still does, and nothing ever keys it.
pub fn surface_ptt_latches(
    latches: Latches,
    toggle: bool,
    available: bool,
    down: bool,
    resampled: &[PttSource],
) -> Latches {
    let mut intent = latches.intent();
    surface_press(&mut intent, toggle, available, down, resampled);
    Latches::from_intent(&intent)
}

/// [`surface_ptt_latches`] on the intent of one transmitter itself: for a front-end that keeps
/// sources the desktop's latches do not have (the phone's screen button and volume keys).
pub fn surface_press(intent: &mut PttIntent, toggle: bool, available: bool, down: bool, resampled: &[PttSource]) {
    match (down, available, toggle) {
        (true, false, _) => intent.hold(PttSource::Surface, false, resampled),
        (true, true, true) => intent.latching_press(PttSource::Surface, resampled),
        (true, true, false) => intent.hold(PttSource::Surface, true, resampled),
        (false, _, true) => {}
        (false, _, false) => intent.hold(PttSource::Surface, false, resampled),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A panel PTT in both modes, its transmitter there and not: nothing keys a transmitter that
    /// is not there, a press on one releases what the panel holds (held or switched on), and a
    /// release lets go as always (on toggle it leaves the switch).
    #[test]
    fn a_panel_ptt_never_keys_a_transmitter_that_is_gone_and_always_lets_go() {
        let none: &[PttSource] = &[];
        let off = Latches::default();
        let on = Latches { surface: true, ..Latches::default() };
        for toggle in [false, true] {
            for from in [off, on] {
                let after = surface_ptt_latches(from, toggle, false, true, none);
                assert!(!after.surface, "a press with the transmitter gone, toggle={toggle}");
            }
            let after = surface_ptt_latches(off, toggle, true, true, none);
            assert!(after.surface, "a press keys it, toggle={toggle}");
        }
        // Push to talk: a release lets go, the transmitter there or not.
        for available in [true, false] {
            assert!(!surface_ptt_latches(on, false, available, false, none).surface);
        }
        // Toggle: a release leaves it, a second press switches it off.
        assert!(surface_ptt_latches(on, true, true, false, none).surface);
        assert!(!surface_ptt_latches(on, true, true, true, none).surface);
        // Another source on the same transmitter is left as it is by the panel's release.
        let midi = Latches { midi: true, surface: true, ..Latches::default() };
        assert!(surface_ptt_latches(midi, false, false, true, none).midi);
    }

    /// Without its equipment a PTT goes on (to only release), a release lets go, the rest stops.
    #[test]
    fn what_goes_through_when_the_equipment_is_gone() {
        use Gate::*;
        use InputValue::*;
        for v in [Press(true), Press(false), Relative(1), Absolute(0.5)] {
            assert_eq!(gate(true, v, false), Run);
            assert_eq!(gate(true, v, true), Run);
        }
        assert_eq!(gate(false, Press(true), true), Run, "a PTT press: only releases there");
        assert_eq!(gate(false, Press(false), true), Run, "a PTT release lets go");
        assert_eq!(gate(false, Press(false), false), Release);
        assert_eq!(gate(false, Press(true), false), Gate::Drop);
        assert_eq!(gate(false, Relative(1), false), Gate::Drop);
        assert_eq!(gate(false, Absolute(0.5), false), Gate::Drop);
    }
}
