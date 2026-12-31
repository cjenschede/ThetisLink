// SPDX-License-Identifier: GPL-2.0-or-later
//! What goes to the screens, the LEDs and the settings of a control surface, for every front-end:
//! what each shows now, worked out every time, and of that only what changed. The front-end carries
//! it to the module (`PanelHost::panel_send`), and says what its dial shows while it learns and what
//! was chosen of a layer being set up.

use std::collections::HashMap;
use std::time::Instant;

use sdr_remote_surface::masterhub::{self, Module};
use sdr_remote_surface::screen::{ScreenContent, Strip};
use sdr_remote_surface::{n4pro, streonor};
use sdr_remote_surface::RadioFunction;

use crate::panel_input::PanelHost;
use crate::panel_leds::{couplings, led_controls, module_leds, screen_colour};
use crate::panel_look::{device_of, moved_shown, on_dial, panel_name, SHOW_MOVED_FOR};
use crate::radio_state::BLINK_HALF_MS;

/// What a front-end puts on a module.
#[derive(Debug, Clone, PartialEq)]
pub enum PanelOutput {
    /// A picture on screen `screen` (keypad key 0..14, 0 for the dial).
    Screen { screen: u8, content: ScreenContent },
    /// One colour and brightness (0..=100) per LED, in the module's LED order.
    Leds(Vec<([u8; 3], u8)>),
    /// The brightness of the module's screens, in percent.
    Brightness(u8),
    /// The brightness of the base's ring, in percent; 0 is out.
    Ring(u8),
    /// The vibration of an N4 Pro on or off, as its `vibration` line says; the panel keeps it.
    Vibration(bool),
}

/// The brightness of the screens of a Streonor or N4 Pro panel while none is chosen, in percent
/// (as measured on the S6 with 50).
pub const STREONOR_BRIGHTNESS: u8 = 50;

/// The brightness of a module's screens while none is chosen, in percent; `None` without screens.
pub fn brightness_of_make(module: Module) -> Option<u8> {
    match module {
        Module::StreonorS6 | Module::N4Pro => Some(STREONOR_BRIGHTNESS),
        Module::Base | Module::Keypad | Module::Fader | Module::Knob | Module::Roller | Module::Dial => {
            masterhub::screen_brightness(module, 100).map(|_| 100)
        }
    }
}

/// The number of keys with a screen on a module (`key0`.. in order).
pub fn screen_keys(module: Module) -> u8 {
    match module {
        Module::Keypad => 15,
        Module::StreonorS6 => streonor::SCREEN_KEYS,
        Module::N4Pro => sdr_remote_surface::n4pro::SCREEN_KEYS,
        Module::Base | Module::Fader | Module::Knob | Module::Roller | Module::Dial => 0,
    }
}

/// The screens of a module that are pictures of their own, each its number and the control it
/// belongs to: the keys (`key0`..), and on an N4 Pro the zones of its strip after them
/// (`strip0`..). The one list of what a screen is called; the dial is a screen of its own kind.
pub fn screens(module: Module) -> Vec<(u8, String)> {
    let keys = (0..screen_keys(module)).map(|k| (k, format!("key{k}")));
    let zones = match module {
        Module::N4Pro => (0..n4pro::STRIP_ZONES).map(|z| (n4pro::SCREEN_KEYS + z, format!("strip{z}"))).collect(),
        Module::Base | Module::Keypad | Module::Fader | Module::Knob | Module::Roller | Module::Dial | Module::StreonorS6 => Vec::new(),
    };
    keys.chain(zones).collect()
}

/// Every screen of a module, each its number and its name: `screens`, and the dial's own (0,
/// `dial`). The one list for what goes over every screen; the controls of each are
/// `mapping::controls_of_screen`.
pub fn every_screen(module: Module) -> Vec<(u8, String)> {
    match module {
        Module::Dial => vec![(0, "dial".to_string())],
        m => screens(m),
    }
}

/// What went to the modules last, so only changes go out.
#[derive(Debug, Default)]
pub struct PanelSent {
    /// Each screen (module serial, screen).
    pub screens: HashMap<(String, u8), ScreenContent>,
    /// The LEDs of each module.
    pub leds: HashMap<String, Vec<([u8; 3], u8)>>,
    /// What each module got of its own settings (the brightness of its screens or its ring), until it is put back.
    pub settings: HashMap<String, PanelOutput>,
    /// The vibration each module got, until it is put back.
    pub vibration: HashMap<String, bool>,
    /// When the dial of a module last showed a power: a turn of before that (also the little one a
    /// press gives) is over when the power goes.
    pub power_shown_at: HashMap<String, Instant>,
}

impl PanelSent {
    /// A module put back shows its firmware's own screens and colours again: all of it goes out anew.
    pub fn put_back(&mut self, serial: &str) {
        self.screens.retain(|(s, _), _| s != serial);
        self.leds.remove(serial);
        self.settings.remove(serial);
        self.vibration.remove(serial);
    }
}

/// Puts on every module what it should show now: the pictures on the screens and the
/// LED colours. Only what changed goes out; the front-end draws and paces it.
pub fn update(h: &mut impl PanelHost) {
    let choice = h.ub_choice();
    let memory = h.panel_memory_mut();
    memory.ub_published = choice;
    memory.ub_shown.clear();
    // The peaks are held over time, so they are stepped every frame, also while no meter draws them:
    // a transmission seen while another layer was on still ends them.
    crate::panel_spectrum::step_peaks(h);
    send_settings(h);
    for panel in h.surface_panels() {
        let modules: Vec<(String, Module, bool)> = h.panel_modules().iter().filter(|(s, m, _)| panel_name(*m, s) == panel).cloned().collect();
        update_panel(h, &panel, modules);
    }
}

/// The settings of a module itself: the brightness of its screens, and of the ring of the base, and
/// whether it vibrates. Sent once when it appears and at each change; a module put back starts with
/// its own again. A module without a `vibration` line is left as it is, and one that does not
/// vibrate is told nothing of it.
fn send_settings(h: &mut impl PanelHost) {
    for (serial, module, _) in h.panel_modules().to_vec() {
        if let Some(on) = h.panel_config().vibration(&serial).filter(|_| module.vibrates()) {
            if h.panel_memory().sent.vibration.get(&serial) != Some(&on) {
                h.panel_send(&serial, PanelOutput::Vibration(on));
                h.panel_memory_mut().sent.vibration.insert(serial.clone(), on);
            }
        }
        let want = match brightness_of_make(module) {
            Some(make) => Some(PanelOutput::Brightness(h.panel_config().screen_brightness(&serial).unwrap_or(make))),
            None => h.panel_config().base_ring.filter(|_| module == Module::Base).map(PanelOutput::Ring),
        };
        let Some(want) = want else { continue };
        if h.panel_memory().sent.settings.get(&serial) != Some(&want) {
            h.panel_send(&serial, want.clone());
            h.panel_memory_mut().sent.settings.insert(serial, want);
        }
    }
}

/// The outputs of one panel's modules, in that panel's layer. "Toon op" and groups stay
/// within a panel, so only its own links are read.
fn update_panel(h: &mut impl PanelHost, panel: &str, modules: Vec<(String, Module, bool)>) {
    let active = h.surface_layer_of_panel(panel);
    let layer = active.as_deref();
    let setup = h.panel_setup_layer(panel);
    let blink_on = (h.panel_blink_from().elapsed().as_millis() / BLINK_HALF_MS) % 2 == 0;
    let cfg = h.panel_config();
    let on = h.panel_groups_on();
    // Where each control shows now (its own screen, or in a group its member's), and the
    // screens of a control that moved just now, with what it does now: over what the screen
    // shows at rest, also over the first member on a screen two groups share.
    // Of two that moved on one screen, the last moved; never over a group key, a layer key,
    // a PTT key or a receiver's meter that is drawn, which stay in sight.
    let links = crate::panel_leds::panel_links(h, &modules, layer);
    let mut moved_on: Vec<(String, String, RadioFunction, Instant)> = Vec::new();
    for (m, c, sm, s) in &links {
        let moved = h.panel_memory().moved.get(&(m.clone(), c.clone())).copied().filter(|t| t.elapsed() < SHOW_MOVED_FOR);
        if let Some(f) = cfg.turn_function(device_of(&modules, m), m, c, layer, on) {
            // An Ultrabeam frequency being chosen stays in sight until it is confirmed or
            // lapses, over anything else that moves there.
            let choosing = (f.chooses_ultrabeam() && h.ub_choice().is_some()).then(Instant::now);
            if let Some(at) = choosing.or(moved) {
                moved_on.push((sm.clone(), s.clone(), f, at));
            }
        }
    }
    let shown = moved_shown(&moved_on, |serial, screen| {
        cfg.stays_in_sight(device_of(&modules, serial), serial, screen, layer) || crate::panel_spectrum::meter_shown_on(h, serial, screen, layer)
    });
    let pairs = couplings(h, &modules, &links, layer);
    let frame_of = |module: &str, screen: &str| screen_colour(&pairs, module, screen);
    let frames: Vec<(String, u8, Option<[u8; 3]>)> = modules
        .iter()
        .flat_map(|(serial, module, _)| match module {
            m => every_screen(*m)
                .into_iter()
                .map(|(k, control)| (serial.clone(), k, crate::panel_input::at_place(h, serial, &control, layer).and_then(|c| frame_of(serial, &c))))
                .collect::<Vec<_>>(),
        })
        .collect();
    let frame = |serial: &str, screen: u8| frames.iter().find(|(s, k, _)| s == serial && *k == screen).and_then(|x| x.2);
    for (serial, module, _) in modules.iter().cloned() {
        match module {
            Module::Keypad | Module::StreonorS6 | Module::N4Pro => {
                // A strip with a receiver's meter on a zone in this layer: the meter as one picture
                // behind its zones, which are cleared so that it shows, but for the one above a
                // carousel that is on, which lies over it. Without, the picture is taken away and the
                // zones are their own. While a layer is set up its zones are chosen, not a meter shown.
                let meter = if module == Module::N4Pro && setup.is_none() { crate::panel_spectrum::strip_meter(h, &serial, layer) } else { None };
                let own = if meter.is_some() { crate::panel_spectrum::strip_zones_of_their_own(h, &serial, layer) } else { Vec::new() };
                let wide: Vec<String> = if meter.is_some() {
                    (0..n4pro::STRIP_ZONES).map(|z| format!("strip{z}")).filter(|z| !own.contains(z)).collect()
                } else {
                    Vec::new()
                };
                if module == Module::N4Pro {
                    let beside = crate::panel_spectrum::strip_beside(&own);
                    let content = match meter {
                        None => ScreenContent::blank(),
                        Some((zone, rx)) => {
                            let view = crate::panel_spectrum::view_at(h, rx, &serial, &zone, layer);
                            crate::panel_spectrum::strip_content(h, rx, view, beside)
                        }
                    };
                    send_screen(h, &serial, n4pro::STRIP_SCREEN, content);
                }
                for (k, control) in screens(module) {
                    // A zone still to be chosen for a layer being set up blinks, over the strip and
                    // over a carousel; the others leave them in sight.
                    let to_choose = setup.as_ref().is_some_and(|l| h.panel_setup_candidates(l, &h.surface_panel(&serial)).contains(&(serial.clone(), control.clone())));
                    // The zone above a carousel's knob, or the key chosen for one, shows the carousel
                    // while it is on.
                    if let Some(content) = crate::panel_look::carousel_content(h.panel_config(), &serial, &control, layer, &h.base_text()).filter(|_| !to_choose) {
                        send_screen(h, &serial, k, content);
                        continue;
                    }
                    if wide.contains(&control) && !to_choose {
                        send_screen(h, &serial, k, ScreenContent { strip: Some(Strip::Clear), ..ScreenContent::blank() });
                        continue;
                    }
                    let content = if let Some(l) = &setup {
                        screen_content_in_setup(h, &serial, &control, l, blink_on)
                    } else {
                        // A zone shows the place of the swipe list it is at (a screen is never a
                        // press, so always one).
                        let screen = control.clone();
                        let control = crate::panel_input::at_place(h, &serial, &control, layer).unwrap_or(control);
                        // What moved just now shows over a key's own content; a key with
                        // nothing of its own keeps showing what is shown on it.
                        let over = shown.iter().find(|(m, s, _)| *m == serial && *s == control).map(|x| x.2);
                        if let (Some(khz), Some(_)) = (h.ub_choice(), over.filter(|f| f.chooses_ultrabeam())) {
                            h.panel_memory_mut().ub_shown.insert((serial.clone(), screen.clone()), Some(khz));
                        }
                        // A receiver's meter on a key, when it is there to be shown; what moved just
                        // now does not show over it.
                        let meter = crate::panel_spectrum::meter_shown_on(h, &serial, &control, layer)
                            .then(|| crate::panel_spectrum::meter_on(h, &serial, &control, layer))
                            .flatten();
                        if let Some(rx) = meter {
                            let view = crate::panel_spectrum::view_at(h, rx, &serial, &control, layer);
                            crate::panel_spectrum::meter_content(h, rx, view)
                        } else {
                            let mut content = match over {
                                Some(f) => h.key_content(f),
                                None => h.screen_content_at(&serial, &control, layer),
                            };
                            // A Go key that shows the frequency being chosen shows the choice.
                            let go = h.panel_config().function_of(device_of(&modules, &serial), &serial, &control, layer) == Some(RadioFunction::UltrabeamGo);
                            if let Some(khz) = h.ub_choice().filter(|_| go && over.is_none() && content.value == h.key_content(RadioFunction::UltrabeamGo).value) {
                                h.panel_memory_mut().ub_shown.insert((serial.clone(), screen), Some(khz));
                            }
                            content.frame = frame(&serial, k);
                            content
                        }
                    };
                    send_screen(h, &serial, k, content);
                }
            }
            Module::Dial => {
                let press = h.panel_config().function_of(device_of(&modules, &serial), &serial, "dialpress", layer);
                let turn = h.panel_config().turn_function(device_of(&modules, &serial), &serial, "dial", layer, h.panel_groups_on());
                // The control of the dial's screen that carries its meter, as `meter_shown_on` has it.
                let meter = sdr_remote_surface::mapping::meter_control_of_screen("dial")
                    .filter(|_| setup.is_none() && crate::panel_spectrum::meter_shown_on(h, &serial, "dial", layer))
                    .and_then(|control| crate::panel_spectrum::meter_on(h, &serial, control, layer).map(|rx| (control, rx)));
                let content = if let Some(c) = h.panel_dial_note(&serial) {
                    c
                } else if let Some(c) = crate::panel_look::carousel_content(h.panel_config(), &serial, "dial", layer, &h.base_text()).filter(|_| {
                    !setup.as_ref().is_some_and(|l| h.panel_setup_candidates(l, &h.surface_panel(&serial)).contains(&(serial.clone(), "dial".to_string())))
                }) {
                    // Its carousel while it is on: before its meter and its power, and while a layer
                    // is set up unless the dial is to be chosen, as a strip's zone.
                    c
                } else if let Some((control, rx)) = meter {
                    // A receiver's meter on its press: in sight, whatever its turn does.
                    let view = crate::panel_spectrum::view_at(h, rx, &serial, control, layer);
                    crate::panel_spectrum::meter_content(h, rx, view)
                } else if let Some(mut c) = press.filter(|_| setup.is_none()).and_then(|f| h.dial_power_content(f, turn)) {
                    // Its press transmits, or the SDR tunes: the power, in its own place.
                    c.frame = frame(&serial, 0);
                    h.panel_memory_mut().sent.power_shown_at.insert(serial.clone(), Instant::now());
                    c
                } else if let Some(l) = &setup {
                    screen_content_in_setup(h, &serial, "dial", l, blink_on)
                } else {
                    let cfg = h.panel_config();
                    let over = shown.iter().find(|(m, s, _)| *m == serial && s == "dial").map(|x| x.2);
                    let own = cfg
                        .turn_function(device_of(&modules, &serial), &serial, "dial", layer, h.panel_groups_on())
                        .map(|f| (f, "dial"))
                        .or_else(|| cfg.function_of(device_of(&modules, &serial), &serial, "dialpress", layer).map(|f| (f, "dialpress")));
                    // A dial whose press does something that stays (a PTT, a layer) does not
                    // show a choice: its press would not confirm it. It shows where the
                    // antenna is.
                    let kept = h.ub_chosen().filter(|_| cfg.stays_in_sight(device_of(&modules, &serial), &serial, "dial", layer));
                    if kept.is_some() {
                        h.set_ub_chosen(None);
                    }
                    let choosing = over.or(own.map(|(f, _)| f)).filter(|f| f.chooses_ultrabeam()).and_then(|f| h.ub_choice().map(|khz| (f, khz)));
                    let mut content = match (over, own) {
                        // A choice waits for its press, so it goes before the look of that
                        // press (its inverse): noted here, where it is what is drawn.
                        _ if choosing.is_some() => {
                            let (f, khz) = choosing.unwrap_or((RadioFunction::UltrabeamGo, 0));
                            h.panel_memory_mut().ub_shown.insert((serial.clone(), "dial".to_string()), Some(khz));
                            h.key_content(f)
                        }
                        (Some(f), _) => h.key_content(f),
                        (None, Some((f, control))) => {
                            let power_at = h.panel_memory().sent.power_shown_at.get(&serial);
                            let moved = h.panel_memory().moved.get(&(serial.clone(), control.to_string())).filter(|at| power_at.is_none_or(|p| *at > p)).copied();
                            h.dial_screen(device_of(&modules, &serial), &serial, control, layer, f, moved)
                        }
                        (None, None) => h.screen_content_at(&serial, "dial", layer),
                    };
                    if kept.is_some() {
                        h.set_ub_chosen(kept);
                    }
                    content.frame = frame(&serial, 0);
                    content
                };
                send_screen(h, &serial, 0, on_dial(content));
            }
            Module::Fader | Module::Knob | Module::Roller | Module::Base => {}
        }
        // Its LEDs, for a module that has them (`led_controls`, the one list), after its screens.
        if led_controls(module).is_some() {
            send_leds(h, &modules, &serial, module, layer, &pairs);
        }
        crate::panel_shown::made(h, &serial, module);
    }
}

/// The LEDs of a module with them, when they changed.
fn send_leds(h: &mut impl PanelHost, modules: &[(String, Module, bool)], serial: &str, module: Module, layer: Option<&str>, pairs: &[(crate::panel_leds::Link, [u8; 3])]) {
    let colours = module_leds(h, modules, serial, module, layer, pairs, &|control| crate::panel_input::at_place(h, serial, control, layer));
    if h.panel_memory().sent.leds.get(serial) != Some(&colours) {
        h.panel_memory_mut().sent.leds.insert(serial.to_string(), colours.clone());
        let number = h.panel_send(serial, PanelOutput::Leds(colours));
        crate::panel_shown::sent_leds(h, serial, number);
    }
}

fn send_screen(h: &mut impl PanelHost, serial: &str, screen: u8, content: ScreenContent) {
    let key = (serial.to_string(), screen);
    if h.panel_memory().sent.screens.get(&key) != Some(&content) {
        h.panel_memory_mut().sent.screens.insert(key, content.clone());
        let number = h.panel_send(serial, PanelOutput::Screen { screen, content });
        crate::panel_shown::sent_screen(h, serial, screen, number);
    }
}

/// What a screen to choose shows while its layer is set up: blinking (what it is above,
/// and nothing) until chosen, then what it is above when kept and nothing when emptied. Above is
/// the layer above that its panel has (`above_on`), as for the choice itself.
fn screen_content_in_setup(h: &impl PanelHost, serial: &str, screen: &str, layer: &str, blink_on: bool) -> ScreenContent {
    let unit = (serial.to_string(), screen.to_string());
    if let Some(t) = sdr_remote_surface::mapping::controls_of_screen(screen).into_iter().find_map(|c| {
        h.panel_config()
            .is_opener_on_chain(serial, c, Some(layer))
            .then(|| h.panel_config().layer_key_of(device_of(h.panel_modules(), serial), serial, c, Some(layer)))
    }) {
        return t.map(|t| h.layer_key_content(&t, serial)).unwrap_or_else(ScreenContent::blank);
    }
    if !h.panel_setup_candidates(layer, &h.surface_panel(serial)).contains(&unit) {
        return h.screen_content_at(serial, screen, Some(layer));
    }
    match h.panel_setup_choice(&unit) {
        None if !blink_on => ScreenContent::blank(),
        Some(false) => ScreenContent::blank(),
        _ => {
            let panel = h.surface_panel(serial);
            h.screen_content_at(serial, screen, h.panel_config().above_on(layer, &|m| h.surface_panel(m) == panel))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each screen of a module, its number and its control: a keypad's 15 keys, an S6's six, an N4
    /// Pro's ten keys and then its four zones, numbered on; each number and each name once, and
    /// each found as a screen of its control (`screen_of`), none of a module without screens.
    #[test]
    fn each_module_names_its_screens() {
        let n4 = screens(Module::N4Pro);
        assert_eq!(n4.len(), 14);
        assert_eq!(n4[9], (9, "key9".to_string()));
        assert_eq!(n4[10..], [(10, "strip0".to_string()), (11, "strip1".to_string()), (12, "strip2".to_string()), (13, "strip3".to_string())]);
        assert_eq!(screens(Module::Keypad).len(), 15);
        assert_eq!(screens(Module::StreonorS6).last(), Some(&(5, "key5".to_string())));
        for m in Module::ALL {
            let list = screens(m);
            let numbers: std::collections::BTreeSet<_> = list.iter().map(|x| x.0).collect();
            assert_eq!(numbers.len(), list.len(), "{m:?}");
            for (_, control) in &list {
                assert_eq!(crate::panel_input::screen_of(m, control).as_deref(), Some(control.as_str()), "{m:?} {control}");
                assert_eq!(sdr_remote_surface::mapping::screen_of_control(control), Some(control.as_str()));
            }
            if screen_keys(m) == 0 {
                assert!(list.is_empty(), "{m:?}");
            }
        }
        assert_eq!(crate::panel_input::screen_of(Module::StreonorS6, "strip0"), None, "only the N4 Pro has a strip");
        assert_eq!(crate::panel_input::screen_of(Module::N4Pro, "strip4"), None);
    }

    /// The modules with an LED per control: the knob module's three knobs, the fader module's five,
    /// the N4 Pro's four rings round its knobs; none on another.
    #[test]
    fn the_modules_with_leds() {
        use crate::panel_leds::LedRow;
        assert_eq!(led_controls(Module::N4Pro), Some(LedRow { turn: "knob", press: "knobpress", count: 4, least: 2.0 }));
        assert_eq!(led_controls(Module::Knob), Some(LedRow { turn: "knob", press: "knobpress", count: 3, least: 0.0 }));
        assert_eq!(led_controls(Module::Fader), Some(LedRow { turn: "fader", press: "", count: 5, least: 0.0 }));
        for m in [Module::Base, Module::Keypad, Module::Roller, Module::Dial, Module::StreonorS6] {
            assert_eq!(led_controls(m), None, "{m:?}");
        }
    }
}
