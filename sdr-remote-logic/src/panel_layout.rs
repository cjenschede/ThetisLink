// SPDX-License-Identifier: GPL-2.0-or-later
//! Where each control of a panel's module stands, for a drawing of the panel: the one list of all
//! of a module's controls with their kind and their screen. `every_control_of_a_decoder_is_placed`
//! holds it to the decoders, both ways.

use sdr_remote_surface::masterhub::Module;
use sdr_remote_surface::{n4pro, ControlKind};

/// One control of a module in the drawing: its name in the file, its kind, its box in cells from
/// the module's top left, and the screen it shows on (`panel_output::screens`, the dial's 0).
#[derive(Debug, Clone, PartialEq)]
pub struct Place {
    pub control: String,
    pub kind: ControlKind,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub screen: Option<u8>,
}

/// The controls of a module and where they stand; none for the base.
pub fn places(module: Module) -> Vec<Place> {
    let place = |control: String, kind, x: f32, y: f32, w: f32, h: f32| Place { control, kind, x, y, w, h, screen: None };
    let screens = crate::panel_output::every_screen(module);
    let screen_of = |control: &str| screens.iter().find(|(_, c)| c == control).map(|(n, _)| *n);
    let keys = |count: u8, across: u8| (0..count).map(move |k| (format!("key{k}"), f32::from(k % across), f32::from(k / across)));
    let mut out: Vec<Place> = match module {
        Module::Base => Vec::new(),
        Module::Keypad => keys(crate::panel_output::screen_keys(module), 5).map(|(c, x, y)| place(c, ControlKind::Button, x, y, 1.0, 1.0)).collect(),
        Module::Fader => (0..5).map(|f| place(format!("fader{f}"), ControlKind::Absolute, f as f32, 0.0, 1.0, 3.0)).collect(),
        // Each roller about two and a half keys long: the two side by side as wide as five keys.
        Module::Roller => (0..2).map(|r| place(format!("roller{r}"), ControlKind::Relative, r as f32 * 2.5, 0.0, 2.5, 1.0)).collect(),
        // In a triangle, as on the module: the first at the bottom left, the second at the bottom
        // right, the third at the top in the middle.
        Module::Knob => [(0.0, KNOB_H), (2.0, KNOB_H), (1.0, 0.0)].iter().enumerate().flat_map(|(k, (x, y))| knob(k as u8, *x, *y, 1.0)).collect(),
        Module::Dial => vec![place("dial".into(), ControlKind::Relative, 0.0, 0.0, 2.0, 2.0), place("dialpress".into(), ControlKind::Button, 0.0, 2.0, 2.0, 0.6)],
        // As on the panel: the six keys at the top left with the three buttons under them, the
        // large knob (`knob0`) at the top right, and the two small ones under it, `knob1` left and
        // `knob2` right.
        Module::StreonorS6 => {
            let mut out: Vec<Place> = keys(crate::panel_output::screen_keys(module), 3).map(|(c, x, y)| place(c, ControlKind::Button, x, y, 1.0, 1.0)).collect();
            out.extend((0..3).map(|b| place(format!("button{b}"), ControlKind::Button, b as f32, 2.0, 1.0, 0.6)));
            out.push(place("knob0".into(), ControlKind::Relative, 3.2, 0.0, 1.6, 1.4));
            out.push(place("knobpress0".into(), ControlKind::Button, 3.2, 1.4, 1.6, KNOB_H - 0.8));
            out.extend(knob(1, 3.0, 1.9, 1.0));
            out.extend(knob(2, 4.0, 1.9, 1.0));
            out
        }
        Module::N4Pro => {
            let across = n4pro::SCREEN_KEYS / 2;
            let mut out: Vec<Place> = keys(n4pro::SCREEN_KEYS, across).map(|(c, x, y)| place(c, ControlKind::Button, x, y, 1.0, 1.0)).collect();
            // The strip over the knobs: a zone above each, and the swipe along all of it.
            let zone = f32::from(across) / f32::from(n4pro::STRIP_ZONES);
            out.extend((0..n4pro::STRIP_ZONES).map(|z| place(format!("strip{z}"), ControlKind::Button, f32::from(z) * zone, 2.0, zone, 0.8)));
            out.push(place("swipe".into(), ControlKind::Relative, 0.0, 2.8, f32::from(across), 0.4));
            out.extend(knobs(n4pro::RINGS as u8, zone, 3.2));
            out
        }
    };
    for p in &mut out {
        p.screen = screen_of(&p.control);
    }
    out
}

/// A knob with its press under it, from its turn to the bottom of its press.
const KNOB_H: f32 = 1.3;

/// `count` knobs side by side, each `w` wide from `y`.
fn knobs(count: u8, w: f32, y: f32) -> Vec<Place> {
    (0..count).flat_map(|k| knob(k, f32::from(k) * w, y, w)).collect()
}

/// Knob `k` at `x`, `y`, `w` wide: its turn above, its press under it.
fn knob(k: u8, x: f32, y: f32, w: f32) -> [Place; 2] {
    [
        Place { control: format!("knob{k}"), kind: ControlKind::Relative, x, y, w, h: 0.8, screen: None },
        Place { control: format!("knobpress{k}"), kind: ControlKind::Button, x, y: y + 0.8, w, h: KNOB_H - 0.8, screen: None },
    ]
}

/// The size of a module in the drawing, in cells: around all its controls.
pub fn size(module: Module) -> (f32, f32) {
    places(module).iter().fold((0.0f32, 0.0f32), |(w, h), p| (w.max(p.x + p.w), h.max(p.y + p.h)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use sdr_remote_surface::{masterhub, streonor, InputValue};
    use std::collections::BTreeMap;

    /// Every control a decoder gives is placed with the kind it gives, and nothing else is placed;
    /// each screen of a module is on its own control, and no two controls overlap.
    #[test]
    fn every_control_of_a_decoder_is_placed() {
        for module in Module::ALL {
            let mut found: BTreeMap<String, ControlKind> = BTreeMap::new();
            let mut take = |inputs: Vec<(String, InputValue)>| {
                for (c, v) in inputs {
                    found.insert(c, v.kind());
                }
            };
            match module {
                Module::StreonorS6 | Module::N4Pro => {
                    for code in 0..=255u8 {
                        for state in [1u8, 0] {
                            let mut r = vec![0u8; 64];
                            r[..9].copy_from_slice(if module == Module::N4Pro { b"ACK\0\0OK\0\0" } else { b"ACK\0\0\0\0\0\0" });
                            (r[9], r[10]) = (code, state);
                            let decoded = if module == Module::N4Pro { n4pro::decode(&mut n4pro::Touch::default(), &r) } else { streonor::decode(&r) };
                            take(decoded.unwrap_or_default());
                        }
                    }
                    if module == Module::N4Pro {
                        // A swipe: a touch, a move along the strip, the finger off.
                        let mut touch = n4pro::Touch::default();
                        let mut down = vec![0u8; 64];
                        down[..9].copy_from_slice(b"ACK\0\0OK\0\0");
                        down[11..13].copy_from_slice(&100u16.to_be_bytes());
                        let mut moved = vec![0u8; 64];
                        moved[..7].copy_from_slice(b"ACK\0ARX");
                        moved[10..12].copy_from_slice(&600u16.to_be_bytes());
                        let mut off = vec![0u8; 64];
                        off[..9].copy_from_slice(b"ACK\0\0OK\0\0");
                        off[9] = 0x38;
                        for r in [down, moved, off] {
                            take(n4pro::decode(&mut touch, &r).unwrap_or_default());
                        }
                    }
                }
                m => {
                    for kind in 0..=255u8 {
                        for sub in 0..=8u8 {
                            let mut d = masterhub::Decoder::new(m);
                            for state in [0u8, 1, 0, 2, 0] {
                                for at in [6usize, 7, 8, 9, 10] {
                                    let mut r = vec![0u8; 64];
                                    r[..5].copy_from_slice(&[0x01, kind, 0x05, 0x00, sub]);
                                    r[6..24].fill(0);
                                    r[at] = state;
                                    take(d.decode(&r).unwrap_or_default());
                                    let mut r = vec![0u8; 64];
                                    r[..5].copy_from_slice(&[0x01, kind, 0x05, 0x00, sub]);
                                    r[6..24].fill(state);
                                    take(d.decode(&r).unwrap_or_default());
                                }
                            }
                        }
                    }
                }
            }
            let placed: BTreeMap<String, ControlKind> = places(module).into_iter().map(|p| (p.control, p.kind)).collect();
            assert_eq!(placed, found, "{module:?}");
            let on_screens: Vec<(u8, String)> = places(module).into_iter().filter_map(|p| p.screen.map(|s| (s, p.control))).collect();
            assert_eq!(on_screens, crate::panel_output::every_screen(module), "{module:?}: its screens");
            // The controls of its screens are the placed controls on a screen of it, both ways.
            let mut of_screens: Vec<String> = crate::panel_output::every_screen(module)
                .iter()
                .flat_map(|(_, s)| sdr_remote_surface::mapping::controls_of_screen(s).into_iter().map(str::to_string).collect::<Vec<_>>())
                .collect();
            let mut on_a_screen: Vec<String> = places(module).into_iter().filter(|p| crate::panel_input::screen_of(module, &p.control).is_some()).map(|p| p.control).collect();
            of_screens.sort();
            on_a_screen.sort();
            assert_eq!(of_screens, on_a_screen, "{module:?}: the controls of its screens");
            // A module's LEDs are its faders and its knobs, no more and no fewer.
            if let Some(row) = crate::panel_leds::led_controls(module) {
                let turned: Vec<String> = places(module).into_iter().filter(|p| p.kind != ControlKind::Button && p.control != "swipe").map(|p| p.control).collect();
                let lit: Vec<String> = (0..row.count).map(|k| format!("{}{k}", row.turn)).collect();
                assert_eq!(turned, lit, "{module:?}: its LED row");
                if !row.press.is_empty() {
                    for k in 0..row.count {
                        assert!(places(module).iter().any(|p| p.control == format!("{}{k}", row.press)), "{module:?}: the press of LED {k}");
                    }
                }
            }
            let mut buttons: Vec<String> = places(module).into_iter().filter(|p| p.kind == ControlKind::Button).map(|p| p.control).collect();
            let mut pressed = crate::panel_shown::press_controls(module);
            buttons.sort();
            pressed.sort();
            assert_eq!(buttons, pressed, "{module:?}: the presses, as `press_controls` has them");
            let all = places(module);
            for (i, a) in all.iter().enumerate() {
                for b in &all[i + 1..] {
                    let apart = a.x + a.w <= b.x + 1e-4 || b.x + b.w <= a.x + 1e-4 || a.y + a.h <= b.y + 1e-4 || b.y + b.h <= a.y + 1e-4;
                    assert!(apart, "{module:?}: {} and {} overlap", a.control, b.control);
                }
            }
        }
        assert_eq!(places(Module::Dial).iter().find(|p| p.control == "dial").and_then(|p| p.screen), Some(0), "the dial's screen");
        assert_eq!(size(Module::N4Pro), (5.0, 4.5));
        assert_eq!(size(Module::Roller), (5.0, 1.0));
        assert_eq!(size(Module::Roller).0, size(Module::Keypad).0, "two rollers as wide as five keys");
    }

    /// The three knobs lie in a triangle, as on the module: the first at the bottom left, the
    /// second at the bottom right, the third at the top in the middle; each press under its knob.
    #[test]
    fn the_three_knobs_lie_in_a_triangle() {
        let at = |c: &str| places(Module::Knob).into_iter().find(|p| p.control == c).map(|p| (p.x, p.y)).unwrap();
        let (k0, k1, k2) = (at("knob0"), at("knob1"), at("knob2"));
        assert!(k0.1 == k1.1 && k2.1 < k0.1, "two below, one above");
        assert!(k0.0 < k2.0 && k2.0 < k1.0, "left, middle, right");
        assert_eq!(k2.0 - k0.0, k1.0 - k2.0, "the top one in the middle");
        for k in 0..3 {
            let (knob, press) = (at(&format!("knob{k}")), at(&format!("knobpress{k}")));
            assert!(press.0 == knob.0 && press.1 > knob.1, "press {k} under its knob");
        }
        assert_eq!(size(Module::Knob), (3.0, 2.0 * KNOB_H));
    }

    /// The Streonor S6 as on the panel: the six keys at the top left, the three buttons under them,
    /// the large knob right of the keys at the top, and the two small ones under it, the second
    /// left of the third; each press under its knob, and the large knob drawn larger.
    #[test]
    fn the_streonor_is_drawn_as_it_is() {
        let at = |c: &str| places(Module::StreonorS6).into_iter().find(|p| p.control == c).unwrap();
        let keys: Vec<Place> = (0..6).map(|k| at(&format!("key{k}"))).collect();
        let right_of_keys = keys.iter().map(|p| p.x + p.w).fold(0.0f32, f32::max);
        let under_keys = keys.iter().map(|p| p.y + p.h).fold(0.0f32, f32::max);
        for b in 0..3 {
            let button = at(&format!("button{b}"));
            assert!(button.y >= under_keys && button.x + button.w <= right_of_keys, "button {b} under the keys");
        }
        let (k0, k1, k2) = (at("knob0"), at("knob1"), at("knob2"));
        assert!(k0.x >= right_of_keys && k0.y == 0.0, "the large one right of the keys, at the top");
        assert!(k1.y > k0.y && k1.y == k2.y && k1.x < k2.x, "the small ones under it, the second left");
        assert!(k1.x >= right_of_keys, "right of the keys");
        let round = |p: &Place| p.w.min(p.h);
        assert!(round(&k0) > round(&k1) && round(&k1) == round(&k2), "the large one larger");
        assert!(k0.w > k1.w && k0.h > k1.h, "larger both ways, not only the taller box");
        for k in 0..3 {
            let (knob, press) = (at(&format!("knob{k}")), at(&format!("knobpress{k}")));
            assert!(press.x == knob.x && press.y >= knob.y + knob.h, "press {k} under its knob");
        }
        assert!(at("knobpress0").y + at("knobpress0").h <= k1.y, "the large one's press over the small ones");
    }
}
