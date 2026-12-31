// SPDX-License-Identifier: GPL-2.0-or-later
//! A press does what the panel shows: not what was made for its screens last, but what is written on
//! them. Every output to a module has a number (`PanelHost::panel_send`), each module thread says up
//! to which number what it was sent is on the module (`PanelHost::panel_shown`), and every input it
//! reads carries that number as it was when the input was read (`PanelEvent::Input`, `reading`): its
//! thread writes one picture a pass, so a screen shows what was made for it some passes later.
//! Everything that holds a press to what a module shows asks here:
//!
//! - a press down does nothing while what the module shows it does differs from what it would do now
//!   (`press_unseen`): after a swipe, a layer key, the carousel, the way back, a group on or off, a
//!   meter that came, until the module has the screens and rings of that on it. A press whose
//!   meaning stayed goes on at once, and a release always does;
//! - a press on a screen that showed an Ultrabeam frequency confirms what it showed on the module,
//!   not what was made for it since (`ub_on_panel`), and a Go key without such a screen confirms
//!   only a choice that a screen of its panel shows (`ub_shown_on_panel`).

use std::collections::HashMap;

use sdr_remote_surface::masterhub::Module;
use sdr_remote_surface::mapping::Act;
use sdr_remote_surface::InputValue;

use crate::panel_input::{press_meaning, Meaning, PanelHost};

/// How many of what a module showed before the latest it shows are kept: an input read before the
/// module took the latest is handled later, with the number of its reading.
const KEPT_BEHIND: usize = 4;

/// What of the outputs to the modules is known to be on them, per module.
#[derive(Debug, Default)]
pub struct OnPanel {
    /// The number of the latest output for each screen (module serial, screen) and for each
    /// module's LEDs: what the module shows once its front-end got that far.
    screens: HashMap<(String, u8), u64>,
    leds: HashMap<String, u64>,
    /// Per module what a press down of each of its controls does (`press_controls`), from which
    /// number on. The first is taken as shown: before it the module showed nothing of ThetisLink.
    meanings: HashMap<String, Vec<(u64, HashMap<String, Meaning>)>>,
    /// Per screen (module serial, screen name) what it showed of an Ultrabeam choice, from which
    /// number on: `None` nothing, `Some(None)` one of the session before, `Some(Some(khz))` that.
    ub: HashMap<(String, String), Vec<(u64, Option<Option<u16>>)>>,
    /// The input being handled, as it was read (`reading`).
    reading: Option<Reading>,
}

/// An input as it was read: its module (`serial`), up to which number that had on it (`shown`), and
/// each other module that was open then up to its number (`others`).
#[derive(Debug, Clone)]
pub struct Reading {
    pub serial: String,
    pub shown: u64,
    pub others: Vec<(String, u64)>,
}

impl OnPanel {
    /// A new session: a frequency a screen showed is of the session before, and confirms nothing.
    pub fn new_session(&mut self) {
        for shown in self.ub.values_mut() {
            for (_, khz) in shown.iter_mut() {
                if let Some(k) = khz {
                    *k = None;
                }
            }
        }
    }

    /// A module put back, come again or gone: nothing of what it was sent before.
    pub fn forget(&mut self, serial: &str) {
        self.screens.retain(|(s, _), _| s != serial);
        self.leds.remove(serial);
        self.meanings.remove(serial);
        self.ub.retain(|(s, _), _| s != serial);
    }

    /// What a screen of a module was made to show of an Ultrabeam choice (`now`), from `number`
    /// on; of what is kept, the latest the module shows (up to `up_to`) and a few before it stay.
    fn keep_ub(&mut self, serial: &str, screen: &str, number: u64, now: Option<Option<u16>>, up_to: u64) {
        let kept = self.ub.entry((serial.to_string(), screen.to_string())).or_default();
        if kept.last().map_or(now.is_some(), |(_, last)| *last != now) {
            kept.push((number, now));
        }
        let_go_behind(kept, up_to);
    }

    /// What a press of each control of a module does (`now`), from `number` on, the first from 0
    /// on; kept as `keep_ub`.
    fn keep_meanings(&mut self, serial: &str, number: u64, now: HashMap<String, Meaning>, up_to: u64) {
        let kept = self.meanings.entry(serial.to_string()).or_default();
        match kept.last() {
            None => kept.push((0, now)),
            Some((_, last)) if *last != now => kept.push((number, now)),
            Some(_) => {}
        }
        let_go_behind(kept, up_to);
    }

    /// How many entries are kept, of the Ultrabeam choices and of the meanings.
    #[cfg(any(test, feature = "testing"))]
    pub fn kept(&self) -> (usize, usize) {
        (self.ub.values().map(Vec::len).sum(), self.meanings.values().map(Vec::len).sum())
    }
}

/// Lets go of what came more than `KEPT_BEHIND` before the latest of `kept` that the module shows
/// (up to number `up_to`).
fn let_go_behind<T>(kept: &mut Vec<(u64, T)>, up_to: u64) {
    if let Some(at) = kept.iter().rposition(|(number, _)| *number <= up_to) {
        kept.drain(..at.saturating_sub(KEPT_BEHIND));
    }
}

/// The latest of `kept` the module shows, up to number `up_to`.
fn shown_of<T>(kept: &[(u64, T)], up_to: u64) -> Option<&T> {
    kept.iter().rev().find(|(number, _)| *number <= up_to).map(|(_, t)| t)
}

/// An input of a module is handled now (`Some`), as it was read; `None` once it is done.
pub fn reading(h: &mut impl PanelHost, read: Option<Reading>) {
    h.panel_memory_mut().on_panel.reading = read;
}

/// Up to which number a module has what it was sent on it. While an input is handled, as it was
/// when the input was read: for its own module and for the others then open, and nothing (0) for
/// a module that was not open then.
fn shown_on(h: &impl PanelHost, serial: &str) -> u64 {
    match &h.panel_memory().on_panel.reading {
        Some(r) if r.serial == serial => r.shown,
        Some(r) => r.others.iter().find(|(s, _)| s == serial).map_or(0, |(_, n)| *n),
        None => h.panel_shown(serial),
    }
}

/// A picture went to a screen of a module, as output `number`.
pub fn sent_screen(h: &mut impl PanelHost, serial: &str, screen: u8, number: u64) {
    h.panel_memory_mut().on_panel.screens.insert((serial.to_string(), screen), number);
}

/// LED colours went to a module, as output `number`.
pub fn sent_leds(h: &mut impl PanelHost, serial: &str, number: u64) {
    h.panel_memory_mut().on_panel.leds.insert(serial.to_string(), number);
}

/// The controls of a module that are pressed: its keys and the zones of its strip (its screens), the
/// presses of its knobs (those with a ring, `led_controls`, and the S6's three), the S6's plain keys
/// and the dial's press. The one list of them; a control not in it is not held to what the module
/// shows (`press_unseen`). `every_press_of_a_decoder_is_listed` holds it to the decoders.
pub fn press_controls(module: Module) -> Vec<String> {
    let (knob_presses, buttons) = match module {
        Module::StreonorS6 => (3, 3),
        m => (crate::panel_leds::led_controls(m).filter(|r| !r.press.is_empty()).map_or(0, |r| r.count), 0),
    };
    let mut controls: Vec<String> = crate::panel_output::screens(module).into_iter().map(|(_, c)| c).collect();
    controls.extend((0..knob_presses).map(|k| format!("knobpress{k}")));
    controls.extend((0..buttons).map(|k| format!("button{k}")));
    if module == Module::Dial {
        controls.push("dialpress".to_string());
    }
    controls
}

/// Everything for a module (`serial`) went out, in an update: what a press of each of its controls
/// does now is kept from the number of the latest output of the module on, and what each screen
/// shows of an Ultrabeam choice (`PanelMemory::ub_shown` holds what was made now) from the number of
/// its picture on.
pub fn made(h: &mut impl PanelHost, serial: &str, module: Module) {
    let up_to = h.panel_shown(serial);
    let meanings: HashMap<String, Meaning> = press_controls(module).into_iter().map(|c| (c.clone(), press_meaning(h, serial, &c))).collect();
    let memory = h.panel_memory_mut();
    let latest = memory
        .on_panel
        .screens
        .iter()
        .filter(|((s, _), _)| s == serial)
        .map(|(_, n)| *n)
        .chain(memory.on_panel.leds.get(serial).copied())
        .max()
        .unwrap_or(0);
    memory.on_panel.keep_meanings(serial, latest, meanings, up_to);
    for (k, name) in crate::panel_output::every_screen(module) {
        let Some(&number) = memory.on_panel.screens.get(&(serial.to_string(), k)) else { continue };
        let now = memory.ub_shown.get(&(serial.to_string(), name.clone())).copied();
        memory.on_panel.keep_ub(serial, &name, number, now, up_to);
    }
}

/// Why a press down of `physical`, a control on a module, does nothing: what the module shows it
/// does (`Meaning`) is not what it would do now, so the screens and rings of what it does now are not
/// on it yet. Not only what it shows at its mark counts, but also what was made for it after that,
/// which may be partly on it already: all of it has to agree with now; and when what it showed at its
/// mark is no longer kept, it is not known, and the press waits too. `None`, and it goes on, when it
/// does agree; for a release, a turn or a slide; for a module nothing was made for yet; and for a
/// control not on the list (`press_controls`). A press that waits only stops (`ptt_to_stop`).
pub fn press_unseen(h: &impl PanelHost, serial: &str, physical: &str, value: InputValue) -> Option<String> {
    if value != InputValue::Press(true) {
        return None;
    }
    let now = press_meaning(h, serial, physical);
    let kept = h.panel_memory().on_panel.meanings.get(serial)?;
    let up_to = shown_on(h, serial);
    let Some(from) = kept.iter().rposition(|(number, _)| *number <= up_to) else {
        return Some(format!("it has up to output {up_to} on it, and what that does is no longer kept; now it would do {now:?}"));
    };
    let shown = kept[from..].iter().find_map(|(_, m)| m.get(physical).filter(|shown| **shown != now))?;
    Some(format!("it has up to output {up_to} on it, where it does {shown:?}; now it would do {now:?}"))
}

/// The transmitters a press of `physical` that waits (`press_unseen`) switches off, of those the
/// panel keys (`ptt_on`: the SDR, radio 1, radio 2): every PTT the module shows on it (at its mark,
/// made after that and perhaps partly on it, or all that is kept when that is not), and the PTT it is
/// now. A press that waits starts nothing, and leaves on no transmitter that it shows or is now.
pub fn ptt_to_stop(h: &impl PanelHost, serial: &str, physical: &str, ptt_on: [bool; 3]) -> Vec<u8> {
    let ptt_of = |m: &Meaning| match m {
        Meaning::Does(_, Act::Run(f)) => f.ptt_target(),
        _ => None,
    };
    let up_to = shown_on(h, serial);
    let kept = h.panel_memory().on_panel.meanings.get(serial).map(Vec::as_slice).unwrap_or_default();
    let from = kept.iter().rposition(|(number, _)| *number <= up_to).unwrap_or(0);
    let mut targets: Vec<u8> = kept[from..]
        .iter()
        .filter_map(|(_, m)| m.get(physical).and_then(ptt_of))
        .chain(ptt_of(&press_meaning(h, serial, physical)))
        .filter(|t| ptt_on[usize::from(*t)])
        .collect();
    targets.sort_unstable();
    targets.dedup();
    targets
}

/// What a screen of a module (its name, `strip1`, `key3`, `dial`) shows on the module of an
/// Ultrabeam choice: `None` nothing, `Some(None)` one of the session before, `Some(Some(khz))` that
/// frequency. What was made for it since and is not on it yet does not count.
pub fn ub_on_panel(h: &impl PanelHost, serial: &str, screen: &str) -> Option<Option<u16>> {
    let kept = h.panel_memory().on_panel.ub.get(&(serial.to_string(), screen.to_string()))?;
    *shown_of(kept, shown_on(h, serial))?
}

/// Whether a screen of a module that is here, of the panel of module `serial`, shows the Ultrabeam
/// frequency `khz` being chosen: what a Go key without such a screen of its own confirms.
pub fn ub_shown_on_panel(h: &impl PanelHost, serial: &str, khz: u16) -> bool {
    let panel = h.surface_panel(serial);
    let here = |s: &str| h.panel_modules().iter().any(|m| m.0 == s) && h.surface_panel(s) == panel;
    let screens: Vec<(String, String)> = h.panel_memory().on_panel.ub.keys().filter(|(s, _)| here(s)).cloned().collect();
    screens.iter().any(|(s, screen)| ub_on_panel(h, s, screen) == Some(Some(khz)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use sdr_remote_surface::{masterhub, n4pro, streonor};
    use std::collections::BTreeSet;

    /// Every control a module's decoder reports a press of is on the list `press_controls` gives:
    /// every code of the two Streonor panels, and every report kind of the MasterHub modules with
    /// every control down and up again. And nothing on the list that no decoder reports.
    #[test]
    fn every_press_of_a_decoder_is_listed() {
        let pressed = |inputs: Vec<(String, InputValue)>, into: &mut BTreeSet<String>| {
            into.extend(inputs.into_iter().filter(|(_, v)| matches!(v, InputValue::Press(_))).map(|(c, _)| c));
        };
        for module in Module::ALL {
            let mut found = BTreeSet::new();
            match module {
                Module::StreonorS6 | Module::N4Pro => {
                    for code in 0..=255u8 {
                        let mut r = vec![0u8; 64];
                        r[..9].copy_from_slice(if module == Module::N4Pro { b"ACK\0\0OK\0\0" } else { b"ACK\0\0\0\0\0\0" });
                        r[9] = code;
                        r[10] = 1;
                        let decoded = if module == Module::N4Pro { n4pro::decode(&mut n4pro::Touch::default(), &r) } else { streonor::decode(&r) };
                        pressed(decoded.unwrap_or_default(), &mut found);
                    }
                }
                m => {
                    for kind in 0..=255u8 {
                        for sub in 0..=8u8 {
                            let mut d = masterhub::Decoder::new(m);
                            for state in [0u8, 1, 0] {
                                let mut r = vec![0u8; 64];
                                r[..5].copy_from_slice(&[0x01, kind, 0x05, 0x00, sub]);
                                r[6..24].fill(state);
                                pressed(d.decode(&r).unwrap_or_default(), &mut found);
                            }
                        }
                    }
                }
            }
            let listed: BTreeSet<String> = press_controls(module).into_iter().collect();
            assert_eq!(found, listed, "{module:?}");
        }
    }

    /// What is kept stops a few behind the latest the module shows, so it never grows past what is
    /// not written yet and those few: over many choices and many changes of what a press does, each
    /// written before the next, twice on one store. Nothing shown yet keeps everything, and the
    /// first meanings count as shown from 0.
    #[test]
    fn what_is_kept_stops_a_few_behind_the_latest_shown() {
        let mut on = OnPanel::default();
        let meaning = |n: u64| HashMap::from([("key0".to_string(), Meaning::Does(format!("key{n}"), Act::Nothing))]);
        for n in 1..=20u64 {
            on.keep_ub("P1", "key0", n, Some(Some(n as u16)), 0);
            on.keep_meanings("P1", n, meaning(n), 0);
        }
        assert_eq!(on.kept(), (20, 20), "nothing shown yet: all of it");
        let kept = &on.meanings["P1"];
        assert_eq!(shown_of(kept, 0), Some(&meaning(1)), "the first counts as shown");
        for pass in 0..2u64 {
            for n in 21 + pass * 100..121 + pass * 100 {
                on.keep_ub("P1", "key0", n, Some(Some(n as u16)), n - 1);
                on.keep_meanings("P1", n, meaning(n), n - 1);
                let (ub, meanings) = on.kept();
                assert!(ub <= KEPT_BEHIND + 2 && meanings <= KEPT_BEHIND + 2, "pass {pass}, at {n}: {ub} and {meanings} kept");
            }
        }
        let kept = &on.ub[&("P1".to_string(), "key0".to_string())];
        assert_eq!(shown_of(kept, 220), Some(&Some(Some(220))), "the latest shown is there");
        assert_eq!(shown_of(kept, 216), Some(&Some(Some(216))), "and a few before it");
    }
}
