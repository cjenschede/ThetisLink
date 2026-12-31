// SPDX-License-Identifier: GPL-2.0-or-later
//! The colours of the LEDs of a panel's faders and knobs, for every front-end: a control and the
//! screen it shows on share one, else the state of its function. A front-end gives what it has
//! (`PanelView`) and sends what comes out.

use sdr_remote_surface::mapping::{chain, led_output};
use sdr_remote_surface::masterhub::Module;

use crate::panel_look::{device_of, PanelView};

/// The function of a control, one that is on, and a control without one.
pub const LED_MAPPED: [u8; 3] = [40, 120, 255];
pub const LED_ON: [u8; 3] = [40, 220, 90];
pub const LED_FREE: [u8; 3] = [0, 0, 0];
/// The colours a chosen screen shares with the controls it shows (their LEDs, its border):
/// one per screen, none of them a state colour of `panel_look` (green, blue, red, grey, the layer purple).
pub const PAIR_COLOURS: [[u8; 3]; 9] = [
    [255, 140, 0],
    [220, 40, 200],
    [0, 200, 220],
    [240, 220, 0],
    [255, 160, 200],
    [255, 255, 255],
    [160, 100, 40],
    [150, 150, 0],
    [255, 210, 150],
];

/// A coupling: control module, control, screen module, screen.
pub type Link = (String, String, String, String);

/// Whether a knob's LED goes off: it has a function, none of its functions (turn, press) can be
/// used, and it is not a layer key or part of a group's colour.
fn leds_dark(turn: Option<bool>, press: Option<bool>, keeps: bool) -> bool {
    !keeps && (turn.is_some() || press.is_some()) && turn != Some(true) && press != Some(true)
}

/// The colour of each coupling (control module, control, screen module, screen): one per group
/// of controls and screens coupled with each other, in the order the groups are first named.
/// So a control, the screen it shows on and the keys that choose its function share one, and
/// no two groups have the same. A group past the last colour gets none rather than one used.
/// `place` gives the colour of a coupling of a place of a swipe list (`SurfaceConfig::list_colour`):
/// a group with one has that of the first `LIST_COLOURS`, and the others go on from there.
fn pair_colours(links: &[Link], place: &dyn Fn(&Link) -> Option<usize>) -> Vec<Option<[u8; 3]>> {
    // Each control and each screen is a point; a coupling joins two. The group of a coupling is
    // the smallest index of a coupling it is joined with.
    let ends = |l: &Link| [(l.0.clone(), l.1.clone()), (l.2.clone(), l.3.clone())];
    let mut group: Vec<usize> = (0..links.len()).collect();
    loop {
        let mut changed = false;
        for i in 0..links.len() {
            for j in 0..links.len() {
                if group[j] < group[i] && ends(&links[i]).iter().any(|e| ends(&links[j]).contains(e)) {
                    group[i] = group[j];
                    changed = true;
                }
            }
        }
        if !changed {
            break;
        }
    }
    let places: Vec<Option<usize>> = links.iter().map(place).collect();
    let of_place = |g: usize| (0..links.len()).filter(|&i| group[i] == g).find_map(|i| places[i]);
    let skip = if places.iter().any(Option::is_some) { LIST_COLOURS } else { 0 };
    let mut order: Vec<usize> = Vec::new();
    group
        .iter()
        .map(|&g| {
            if let Some(c) = of_place(g) {
                return PAIR_COLOURS.get(c).copied();
            }
            let i = order.iter().position(|&o| o == g).unwrap_or_else(|| {
                order.push(g);
                order.len() - 1
            });
            PAIR_COLOURS.get(skip + i).copied()
        })
        .collect()
}

/// How many colours the places of a swipe list go round: the first of `PAIR_COLOURS`, as many as
/// an N4 Pro has knobs, so the four in sight are never two the same.
const LIST_COLOURS: usize = sdr_remote_surface::n4pro::RINGS;

/// Where the turning controls of a panel's `modules` show in `layer` (`surface_links`), only theirs:
/// "show on" and groups stay within a panel.
pub fn panel_links(v: &impl PanelView, modules: &[(String, Module, bool)], layer: Option<&str>) -> Vec<Link> {
    v.surface_links(layer).into_iter().filter(|(m, _, _, _)| modules.iter().any(|x| x.0 == *m)).collect()
}

/// The couplings of a panel's `modules` in `layer` with their colour: a turning control and the
/// screen it shows on share one, where the control does something in this layer.
pub fn couplings(v: &impl PanelView, modules: &[(String, Module, bool)], links: &[Link], layer: Option<&str>) -> Vec<(Link, [u8; 3])> {
    links
        .iter()
        .zip(pair_colours(links, &|(m, c, _, _)| v.panel_config().list_colour(m, c, layer)))
        .filter(|((m, c, _, _), _)| v.panel_config().turn_function(device_of(modules, m), m, c, layer, v.panel_groups_on()).is_some())
        .filter_map(|(l, c)| c.map(|c| (l.clone(), c)))
        .collect()
}

/// The colour a turning control shares with the screen it shows on, for its outline in a drawing
/// of the panel.
pub fn control_colour(couplings: &[(Link, [u8; 3])], module: &str, control: &str) -> Option<[u8; 3]> {
    couplings.iter().find(|((m, c, _, _), _)| m == module && c == control).map(|(_, c)| *c)
}

/// The colour a screen shares with a control, for its border.
pub fn screen_colour(couplings: &[(Link, [u8; 3])], module: &str, screen: &str) -> Option<[u8; 3]> {
    couplings.iter().find(|((_, _, sm, s), _)| sm == module && s == screen).map(|(_, c)| *c)
}

/// The LEDs of a module: the turning control's name and its press's (empty without one), how
/// many, and the lowest brightness above off at which they still show their colour (a lower one
/// is taken up to it; 0 for a module whose LEDs dim right down).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LedRow {
    pub turn: &'static str,
    pub press: &'static str,
    pub count: u8,
    pub least: f32,
}

/// The controls of a module with an LED each: a fader module's faders, a knob module's knobs, an
/// N4 Pro's knob rings. The one list of them, for the LEDs and for their brightness on the tab.
pub fn led_controls(module: Module) -> Option<LedRow> {
    let row = |turn, press, count, least| Some(LedRow { turn, press, count, least });
    match module {
        Module::Fader => row("fader", "", 5, 0.0),
        Module::Knob => row("knob", "knobpress", 3, 0.0),
        Module::N4Pro => row("knob", "knobpress", sdr_remote_surface::n4pro::RINGS as u8, sdr_remote_surface::n4pro::RING_LEAST),
        Module::Base | Module::Keypad | Module::Roller | Module::Dial | Module::StreonorS6 => None,
    }
}

/// The LEDs of a module with them (`led_controls`), each its colour and its brightness; none for
/// another module. `at` gives the control a ring's knob is at (`panel_input::at_place`), so a
/// ring's colour goes with the place of a swipe list; its brightness stays with the ring, as set
/// for it on the tab.
pub fn module_leds(
    v: &impl PanelView,
    modules: &[(String, Module, bool)],
    serial: &str,
    module: Module,
    layer: Option<&str>,
    couplings: &[(Link, [u8; 3])],
    at: &dyn Fn(&str) -> Option<String>,
) -> Vec<([u8; 3], u8)> {
    let Some(LedRow { turn, press, count, least }) = led_controls(module) else { return Vec::new() };
    let cfg = v.panel_config();
    let dev = device_of(modules, serial);
    // Each LED in its colour and at the brightness of its `led` line in the layer, at least the
    // module's least above off; below 1 the module gets 1 and the colour is dimmed.
    (0..count)
        .map(|i| {
            let ring = format!("{turn}{i}");
            let level = cfg.brightness(serial, &ring, layer);
            let turn = at(&ring).unwrap_or(ring);
            let press = (!press.is_empty()).then(|| at(&format!("{press}{i}"))).flatten();
            let (brightness, share) = led_output(if level > 0.0 { level.max(least) } else { level });
            let turned = cfg.turn_function(dev, serial, &turn, layer, v.panel_groups_on());
            let pressed = press.as_ref().and_then(|p| cfg.function_of(dev, serial, p, layer));
            let layer_key = press.as_ref().and_then(|p| cfg.layer_key_of(dev, serial, p, layer));
            let on = pressed.and_then(|f| v.is_on(f)).or(layer_key.as_deref().map(|t| chain(layer).contains(&t)));
            let paired = couplings.iter().find(|((m, c, _, _), _)| m == serial && (*c == turn || Some(c) == press.as_ref())).map(|x| x.1);
            // Off when every function on it is of equipment that is not there; a layer key, a
            // group's colour or a knob without a function stay.
            let brightness = if leds_dark(turned.map(|f| v.available(f)), pressed.map(|f| v.available(f)), layer_key.is_some() || paired.is_some()) {
                0
            } else {
                brightness
            };
            // A place of a swipe list is in its colour of the four, also without a screen and also
            // with another place on the same zone (a pair takes the colour of its first).
            let listed = cfg.list_colour(serial, &turn, layer).and_then(|c| PAIR_COLOURS.get(c).copied());
            let colour = match (listed.or(paired), on, turned.or(pressed).is_some() || layer_key.is_some()) {
                (Some(colour), _, _) => colour,
                (None, Some(true), _) => LED_ON,
                (None, _, true) => LED_MAPPED,
                (None, _, false) => LED_FREE,
            };
            (colour.map(|c| (c as f32 * share).round() as u8), brightness)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::panel_look::*;

    /// One colour per group of coupled controls and screens: controls on one screen share it, a
    /// knob and its choosers too, two groups never do, no state colour is one of them, and a
    /// group past the last colour gets none.
    #[test]
    fn each_coupling_has_a_colour_of_its_own() {
        let d = |module: &str, control: &str, screen: &str| (module.to_string(), control.to_string(), "P1".to_string(), screen.to_string());
        let c = pair_colours(&[d("K1", "knob0", "key4"), d("K1", "knob1", "key5"), d("F1", "fader0", "key4")], &|_| None);
        assert_eq!(c[0], c[2], "one screen, one colour");
        assert_ne!(c[0], c[1]);
        // A knob shown on key4 and chosen by key2 and key3: one colour for all, and a knob shown
        // on key3 joins it.
        let c = pair_colours(&[d("K1", "knob0", "key4"), d("K1", "knob1", "key9"), d("K1", "knob0", "key2"), d("K1", "knob0", "key3"), d("K1", "knob2", "key3")], &|_| None);
        assert_eq!([c[0], c[2], c[3], c[4]], [c[0]; 4]);
        assert_ne!(c[0], c[1]);
        assert_eq!(c[1], Some(PAIR_COLOURS[1]), "the order the groups are named");
        for (i, a) in PAIR_COLOURS.iter().enumerate() {
            assert!(PAIR_COLOURS[i + 1..].iter().all(|b| b != a), "{a:?} twice");
            for state in [KEY_OFF, KEY_ON, KEY_TRANSMIT, KEY_PLAIN, KEY_NOT_TUNED, KEY_NOT_AVAILABLE, LAYER_OFF, LAYER_ON, LAYER_SETUP, LED_MAPPED, LED_ON, LED_FREE] {
                assert_ne!(*a, state);
            }
        }
        let many: Vec<_> = (0..PAIR_COLOURS.len() + 1).map(|k| d("K1", &format!("knob{k}"), &format!("key{k}"))).collect();
        let c = pair_colours(&many, &|_| None);
        assert_eq!(c.iter().flatten().count(), PAIR_COLOURS.len());
        assert_eq!(c.last(), Some(&None));
        // The places of a swipe list go round the first four by their number, whatever the order
        // they are named in; a key coupled with a place has its colour, the other groups go on
        // after the four.
        let place = |l: &Link| l.1.strip_prefix("knob").and_then(|n| n.parse::<usize>().ok()).map(|n| n % LIST_COLOURS);
        let links = [d("N4", "knob5", "strip5"), d("N4", "knob0", "strip0"), d("P1", "key0", "key0"), d("N4", "knob4", "strip4"), d("N4", "knob1", "key2"), d("P1", "key1", "key1")];
        let c = pair_colours(&links, &place);
        assert_eq!(c, [Some(PAIR_COLOURS[1]), Some(PAIR_COLOURS[0]), Some(PAIR_COLOURS[4]), Some(PAIR_COLOURS[0]), Some(PAIR_COLOURS[1]), Some(PAIR_COLOURS[5])]);
    }
    /// A knob's LED goes off only when it has a function and none can be used; never on a layer
    /// key or a group's colour, and a knob without a function keeps its own colour.
    #[test]
    fn a_led_goes_off_only_when_nothing_on_it_can_act() {
        assert!(leds_dark(Some(false), None, false));
        assert!(leds_dark(Some(false), Some(false), false));
        assert!(leds_dark(None, Some(false), false));
        assert!(!leds_dark(Some(false), Some(true), false), "the press still works");
        assert!(!leds_dark(Some(true), Some(false), false), "the turn still works");
        assert!(!leds_dark(Some(false), None, true), "a layer key or a group");
        assert!(!leds_dark(None, None, false), "no function");
    }
}
