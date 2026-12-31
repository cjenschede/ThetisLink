// SPDX-License-Identifier: GPL-2.0-or-later
//! What an input of a control surface does, for every front-end: a press, a turn or a slide goes to
//! the layer, the group or the function its control has now, and a PTT lets go of what it was
//! pressed on. Learning a control and the screen the layout is made on are the front-end's, and come
//! before it (`let_go` goes before those; what reads a dial being set up sees an input first, and
//! passes every release on).

use std::collections::HashMap;
use std::time::Instant;

use sdr_remote_surface::mapping::{screen_of_control, turn_of_press, Act};
use sdr_remote_surface::masterhub::Module;
use sdr_remote_surface::screen::ScreenContent;
use sdr_remote_surface::{InputValue, RadioFunction};

use crate::panel_look::{device_of, PanelView};
use crate::panel_output::{PanelOutput, PanelSent};
use crate::panel_ptt::{gate, CarouselTakes, Gate, PttKeys};
use crate::panel_step::StepMemory;
use crate::radio_function::{run_absolute, run_press, RadioHost};

/// What the panels remember from one input to the next.
#[derive(Debug, Default)]
pub struct PanelMemory {
    /// The keys held down on a PTT.
    pub ptt: PttKeys,
    /// What the carousels took of the panel file when it was seen last (`file_seen`).
    pub taken: CarouselTakes,
    /// A carousel took a key with the TUNE on it while a TUNE started here could not be stopped
    /// (no link, or Thetis off): `file_seen` tries again each frame until none of ours is on. Kept
    /// over a new session, which is when it is stopped.
    pub tune_owed: bool,
    /// The position a turning control set last on each function.
    pub steps: StepMemory,
    /// When each control last moved (module serial, control), for the screens.
    pub moved: HashMap<(String, String), Instant>,
    /// The Ultrabeam frequency each screen was made to show to be confirmed (module serial,
    /// screen), in kHz; `None` on one that shows a choice of the session before. By the screen as
    /// it is on the module (`strip1`), not the place of a swipe list it shows. What a press
    /// confirms is what the module shows of it (`panel_shown`), whatever was made since.
    pub ub_shown: HashMap<(String, String), Option<u16>>,
    /// The Ultrabeam frequency being chosen when the screens were made; what a module shows of
    /// it, `panel_shown`.
    pub ub_published: Option<u16>,
    /// What the modules show, as sent.
    pub sent: PanelSent,
    /// The peaks the receivers' meters hold (`panel_spectrum::step_peaks`).
    pub peaks: crate::panel_spectrum::Peaks,
    /// What the meters keep of each receiver's spectra, for their spectrum and waterfall.
    pub spectra: crate::panel_spectrum::Spectra,
    /// Where each swipe list is (module serial, layer): the place on its first knob. Kept over a
    /// new session; a module that comes (again) starts at the first place.
    pub swipe: HashMap<(String, Option<String>), usize>,
    /// What of the outputs is on the modules (`panel_shown`).
    pub on_panel: crate::panel_shown::OnPanel,
    /// Where each MasterHub module lies on its base, or why it has no place (`panel_base`).
    pub base_spots: crate::panel_base::Spots,
}

impl PanelMemory {
    /// A new session: a next step goes on from what its server says, a press on a screen that
    /// still shows a choice does not confirm what is chosen in this one, and a meter holds no peak,
    /// its waterfall no spectrum, of the session before. The held PTT keys go with the PTT itself.
    pub fn new_session(&mut self) {
        self.steps.clear();
        self.peaks = Default::default();
        self.spectra = Default::default();
        self.ub_shown.values_mut().for_each(|khz| *khz = None);
        self.on_panel.new_session();
        self.ub_published = None;
    }
}

/// A front-end with a control surface, as its inputs change it.
pub trait PanelHost: PanelView + RadioHost {
    fn panel_memory(&self) -> &PanelMemory;
    fn panel_memory_mut(&mut self) -> &mut PanelMemory;
    /// A panel's layer while its keys are still to be chosen.
    fn panel_setup_layer(&self, panel: &str) -> Option<String>;
    /// The screens to choose in that layer on that panel: module serial and screen.
    fn panel_setup_candidates(&self, layer: &str, panel: &str) -> Vec<(String, String)>;
    /// One of them pressed: kept, or left empty.
    fn panel_choose(&mut self, module: String, screen: String);
    /// Puts a layer on for a panel, or its base.
    fn panel_set_layer(&mut self, panel: &str, next: Option<String>);
    /// Switches a group; whether it is on then.
    fn panel_toggle_group(&mut self, name: &str) -> bool;
    /// Switches the carousel of a module on or off and keeps that in the file; whether it is on then.
    fn panel_switch_carousel(&mut self, module: &str) -> bool;
    /// A key of a panel on the PTT of `target` goes down or up (`surface_ptt_latches`).
    fn panel_ptt(&mut self, target: u8, down: bool, available: bool);
    /// Releases every PTT the panels hold; `why` is for the log.
    fn panel_release_ptt(&mut self, why: &str);
    /// Stops a TUNE of Thetis started here (`TuneButton::stop_ours`), and only that: one of
    /// another client stays; `why` is for the log. Whether one of ours is still on after
    /// (`TuneButton::holds_ours`): without a link or Thetis it cannot be stopped yet.
    fn panel_stop_tune(&mut self, why: &str) -> bool;
    /// What was chosen for a screen of the layer being set up: kept, empty, or nothing yet.
    fn panel_setup_choice(&self, unit: &(String, String)) -> Option<bool>;
    /// From when the screens still to be chosen blink, on first.
    fn panel_blink_from(&self) -> Instant;
    /// What a dial shows while it learns and just after.
    fn panel_dial_note(&self, serial: &str) -> Option<ScreenContent>;
    /// Carries an output to its module; its number (`panel_shown`).
    fn panel_send(&mut self, serial: &str, output: PanelOutput) -> u64;
    /// Up to which number what was sent to a module is on it (`panel_shown`); nothing (0) for a
    /// module that is not open.
    fn panel_shown(&self, serial: &str) -> u64;
    /// What the meter on a control's screen shows in `layer` from now on, kept in the layout's file.
    fn panel_set_view(&mut self, module: &str, control: &str, layer: Option<&str>, view: sdr_remote_surface::mapping::View);
}

/// A control of an N4 Pro's knob as the place of its layer's swipe list it is at now
/// (`SurfaceConfig::swiped`); any other control as it is. Every input, screen and ring of a knob
/// goes through this, so a place does on the panel what is shown above it. While its layer is
/// set up a knob is itself: what is chosen there is the knob's own. `None` for a press at the
/// place of a carousel's knob, which is the carousel's on that knob only.
pub fn at_place(h: &impl PanelHost, serial: &str, control: &str, layer: Option<&str>) -> Option<String> {
    if !h.panel_modules().iter().any(|m| m.0 == serial && m.1 == Module::N4Pro) || h.panel_setup_layer(&h.surface_panel(serial)).is_some() {
        return Some(control.to_string());
    }
    let first = h.panel_memory().swipe.get(&(serial.to_string(), layer.map(str::to_string))).copied().unwrap_or(0);
    h.panel_config().swiped(serial, control, layer, first)
}

/// A swipe over an N4 Pro's strip in a layer with a swipe list moves the list: as many places as
/// the finger went of the strip's width (the whole strip all its knobs, at least one), to the right
/// toward its first place, to the left toward its last, and no further than its ends. `units` is
/// the distance in steps of `n4pro::SWIPE_UNIT`. False, and nothing done, without a list, and
/// while the layer is set up (`at_place`).
pub fn swipe(h: &mut impl PanelHost, serial: &str, layer: Option<&str>, units: i8) -> bool {
    if !h.panel_modules().iter().any(|m| m.0 == serial && m.1 == Module::N4Pro) || h.panel_setup_layer(&h.surface_panel(serial)).is_some() {
        return false;
    }
    let Some(list) = h.panel_config().swipe_list(serial, layer) else { return false };
    let key = (serial.to_string(), layer.map(str::to_string));
    let was = h.panel_memory().swipe.get(&key).copied().unwrap_or(0).min(list.last_first());
    let px = i32::from(units) * sdr_remote_surface::n4pro::SWIPE_UNIT;
    let places = places_swiped(px, list.knobs.len());
    let now = if px > 0 { was.saturating_sub(places) } else { (was + places).min(list.last_first()) };
    h.panel_memory_mut().swipe.insert(key, now);
    log::info!(
        "Surface: list of {serial} in {} swiped {px} px to place {} of {}",
        layer.unwrap_or("the base"),
        list.places[now] + 1,
        list.places.len()
    );
    true
}

/// How many places a swipe of `px` pixels moves a list shown on `knobs` knobs: its share of the
/// strip's width times the knobs, rounded, at least one.
pub fn places_swiped(px: i32, knobs: usize) -> usize {
    let share = px.unsigned_abs() as f32 / sdr_remote_surface::n4pro::STRIP_WIDTH as f32;
    ((share * knobs as f32).round() as usize).max(1)
}

/// The screen name of a control on a module with screens: a key with a screen, or the dial.
pub fn screen_of(module: Module, control: &str) -> Option<String> {
    let screen = sdr_remote_surface::mapping::screen_of_control(control)?;
    crate::panel_output::every_screen(module).into_iter().any(|(_, s)| s == screen).then(|| screen.to_string())
}

/// The panel file as it is now, each frame (`panel_frame::before_events`): a carousel that newly
/// takes a control (as its switch, or as its screen while it is on) with a PTT on it lets go of
/// every PTT the panels hold, and one with the TUNE of Thetis on it stops a TUNE started here
/// (`panel_stop_tune`), since what was switched on there could not be switched off from it again.
/// A TUNE that cannot be stopped in that frame is tried again each frame (`tune_owed`): the look
/// moves on, so the take is not seen twice. The one place for both front-ends; a layer change
/// alone leaves a PTT as it is.
///
/// Two looks a frame apart do not see what happens within one frame (the carousel off, the key
/// pressed, the carousel on again). A press there waits instead (`panel_shown::press_unseen`): the
/// carousel changes what the key shows, and a press that would not do what its key shows is not
/// run.
pub fn file_seen(h: &mut impl PanelHost) {
    let now = crate::panel_ptt::Look::of(h.panel_config());
    let took = h.panel_memory_mut().taken.newly_take(now);
    if took.ptt {
        h.panel_release_ptt("a carousel took the key");
    }
    if took.tune || h.panel_memory().tune_owed {
        let still = h.panel_stop_tune(if took.tune { "a carousel took the key" } else { "a carousel took the key before" });
        if took.tune && still {
            log::warn!("Surface: a carousel took a key with our TUNE on it, which cannot be stopped now (no link or no Thetis); tried again each frame");
        }
        h.panel_memory_mut().tune_owed = still;
    }
}

/// A key pressed on a PTT lets go of that transmitter (hold-to-talk stops, switched on stays).
/// False for a key that holds none.
pub fn let_go(h: &mut impl PanelHost, serial: &str, control: &str) -> bool {
    let Some(target) = h.panel_memory_mut().ptt.take(serial, control) else {
        return false;
    };
    h.panel_ptt(target, false, true);
    true
}

/// Notes that a control moved, so its screen shows it for a while. A press down ends that for
/// its own turn and for what is shown on its key: pressed right after a turn, the screen
/// shows what the press did.
pub fn note_moved(h: &mut impl PanelHost, serial: &str, control: &str, value: InputValue) {
    if matches!(value, InputValue::Press(true)) {
        let layer = h.surface_layer_of(serial);
        for (m, c, sm, s) in h.surface_links(layer.as_deref()) {
            // The screen of the pressed control: its key, or the dial for its press.
            if sm == serial && screen_of_control(control) == Some(s.as_str()) {
                h.panel_memory_mut().moved.remove(&(m, c));
            }
        }
        if let Some(turn) = turn_of_press(control) {
            h.panel_memory_mut().moved.remove(&(serial.to_string(), turn));
        }
    }
    h.panel_memory_mut().moved.insert((serial.to_string(), control.to_string()), Instant::now());
}

/// Whether the screen of a control shows an Ultrabeam frequency on the module (`panel_shown`, also
/// one a new session made stale): a press there is about that frequency. The control as it is on
/// the module.
fn ub_on_screen(h: &impl PanelHost, serial: &str, control: &str) -> bool {
    let screen = sdr_remote_surface::mapping::screen_of_control(control).unwrap_or(control);
    crate::panel_shown::ub_on_panel(h, serial, screen).is_some()
}

/// What a press down of `physical`, a control on a module, does now, as far as a module can show
/// it: the carousel's press at the place of its knob, a frequency to confirm on its screen (with
/// the place it is at; which frequency is the screen's own, `panel_shown::ub_on_panel`), a
/// receiver's meter that takes the press, or what the control at its place does. What a module
/// shows a press does is this, as it was when its screens were made (`panel_shown::made`).
#[derive(Debug, Clone, PartialEq)]
pub enum Meaning {
    CarouselPlace,
    Confirms(String),
    Meter(sdr_remote_surface::Receiver),
    Does(String, Act),
}

/// What a press down of `physical` does now (`Meaning`), routed as `input` routes it; a frequency
/// to confirm as the screens were last made (`PanelMemory::ub_shown`).
pub fn press_meaning(h: &impl PanelHost, serial: &str, physical: &str) -> Meaning {
    let layer = h.surface_layer_of(serial);
    let Some(control) = at_place(h, serial, physical, layer.as_deref()) else { return Meaning::CarouselPlace };
    let screen = screen_of_control(physical).unwrap_or(physical);
    if h.panel_memory().ub_shown.contains_key(&(serial.to_string(), screen.to_string())) {
        return Meaning::Confirms(control);
    }
    let r = route(h, serial, physical, &control, InputValue::Press(true), false);
    match r.meter {
        Some(rx) => Meaning::Meter(rx),
        None => Meaning::Does(r.control, r.act),
    }
}

/// Where an input goes and what it does there, the one routing for `input` and `press_meaning`.
struct Routed {
    physical: String,
    control: String,
    value: InputValue,
    press: Option<bool>,
    /// A receiver's meter that is drawn and takes this press.
    meter: Option<sdr_remote_surface::Receiver>,
    /// The screen of the control, while a layer is set up, to choose.
    unit: Option<(String, String)>,
    act: Act,
}

/// Routes an input of `control` (`physical` on the module), with an Ultrabeam frequency a screen
/// shows in it (`with_ub`) or not.
fn route(h: &impl PanelHost, serial: &str, physical: &str, control: &str, value: InputValue, with_ub: bool) -> Routed {
    let panel = h.surface_panel(serial);
    let active = h.surface_layer_of_panel(&panel);
    let setup = h.panel_setup_layer(&panel);
    let module = h.panel_modules().iter().find(|m| m.0 == serial).map(|m| m.1);
    // An Ultrabeam frequency that a screen showed last: a press there confirms it (in `input`),
    // before a meter that may have come since (its receiver back) and that the screen has not
    // shown yet. A tap anywhere on a strip that shows a meter is a press of the zone that carries
    // it, but on the zone of a carousel that lies over it, on a zone that stays in sight (a layer
    // key, the way back, a group key, a PTT), and on a zone that showed a frequency to confirm;
    // what the other zones do waits while the meter is there.
    let tapped_ub = with_ub && ub_on_screen(h, serial, physical);
    let on_meter = (setup.is_none() && module == Some(Module::N4Pro) && control.starts_with("strip") && !tapped_ub)
        .then(|| crate::panel_spectrum::strip_meter(h, serial, active.as_deref()))
        .flatten()
        .filter(|_| !crate::panel_spectrum::strip_zones_of_their_own(h, serial, active.as_deref()).iter().any(|z| z == control))
        .map(|(zone, _)| zone);
    // There is no meter on a strip in a layer with a swipe list, so the zone is the place.
    let physical = on_meter.as_deref().unwrap_or(physical);
    let control = on_meter.as_deref().unwrap_or(control);
    // A swipe that is no list's turns its function one step, however far it went.
    let value = match value {
        InputValue::Relative(units) if control == "swipe" => InputValue::Relative(units.signum()),
        other => other,
    };
    let press = match value {
        InputValue::Press(down) => Some(down),
        _ => None,
    };
    // A receiver's meter that is drawn takes its press, whatever else is set on its screen: a group's
    // member whose knob is gone shows nothing there, so it takes nothing either. But for a frequency
    // to confirm (above).
    let screen = sdr_remote_surface::mapping::screen_of_control(control).unwrap_or(control);
    let meter = (setup.is_none() && press == Some(true) && !(with_ub && ub_on_screen(h, serial, physical)))
        .then(|| h.panel_config().function_of(device_of(h.panel_modules(), serial), serial, control, active.as_deref()).and_then(|f| f.meter()))
        .flatten()
        .filter(|_| crate::panel_spectrum::meter_shown_on(h, serial, screen, active.as_deref()));
    let unit = module.and_then(|m| screen_of(m, control)).map(|screen| (serial.to_string(), screen));
    let candidate = match (&setup, &unit) {
        (Some(l), Some(u)) => h.panel_setup_candidates(l, &h.surface_panel(serial)).contains(u),
        _ => false,
    };
    let act = h.panel_config().act(device_of(h.panel_modules(), serial), serial, control, press, active.as_deref(), setup.is_some(), candidate, h.panel_groups_on());
    Routed { physical: physical.to_string(), control: control.to_string(), value, press, meter, unit, act }
}

/// What an input does now, in the layer that is on: of `control`, the place of a swipe list that
/// `physical`, the control on the module, is at (`at_place`; the same without a list).
pub fn input(h: &mut impl PanelHost, serial: &str, physical: &str, control: &str, value: InputValue) {
    let panel = h.surface_panel(serial);
    let active = h.surface_layer_of_panel(&panel);
    let setup = h.panel_setup_layer(&panel);
    let Routed { physical, control, value, press, meter, unit, mut act } = route(h, serial, physical, control, value, true);
    let (physical, control) = (physical.as_str(), control.as_str());
    if let Some(rx) = meter {
        crate::panel_spectrum::next_view(h, rx, serial, control, active.as_deref());
        return;
    }
    // A press on a screen that shows an Ultrabeam frequency being chosen confirms it,
    // in place of what that key does else, and a confirming key what a screen of its
    // panel shows. One that lapsed or changed since it was shown moves nothing, and the
    // key does not do something else either.
    if press == Some(true) && setup.is_none() {
        let choice = h.ub_choice();
        let shown = screen_of_control(physical).and_then(|s| crate::panel_shown::ub_on_panel(h, serial, s));
        let confirms = match shown {
            Some(khz) => Some(khz.is_some() && choice == khz),
            None if act == Act::Run(RadioFunction::UltrabeamGo) => choice.map(|khz| crate::panel_shown::ub_shown_on_panel(h, serial, khz)),
            None => None,
        };
        match confirms {
            Some(true) => act = Act::Run(RadioFunction::UltrabeamGo),
            Some(false) => {
                log::info!("Surface: the Ultrabeam frequency on that screen is no longer the one chosen, press ignored");
                act = Act::Nothing;
            }
            None => {}
        }
    }
    let f = match act {
        Act::Nothing => return,
        Act::Choose => {
            if let Some((module, screen)) = unit {
                h.panel_choose(module, screen);
            }
            return;
        }
        Act::Layer(next) => {
            h.panel_set_layer(&panel, next);
            return;
        }
        // The carousel goes to its next layer the way a layer key does, so a PTT held stays as it is.
        Act::CarouselTurn => {
            if let InputValue::Relative(steps) = value {
                if let Some(next) = h.panel_config().carousel_next(serial, active.as_deref(), steps) {
                    h.panel_set_layer(&panel, next);
                }
            }
            return;
        }
        // A carousel of its own: on, the panel goes to its first layer; off, back to the base,
        // where the knob is its own again. One with the base as its place 0: out of sight and back,
        // the panel staying in its layer.
        Act::CarouselSwitch => {
            // The carousel this control switches: its knob's own, or a roller's on a key of
            // another module.
            let Some(module) = h.panel_config().carousel_switched_by(serial, &control).map(|c| c.module.clone()) else { return };
            let on = h.panel_switch_carousel(&module);
            let Some(c) = h.panel_config().carousel_of(&module).cloned() else { return };
            let serial = module.as_str();
            if c.with_base {
                log::info!("Surface: carousel of {serial} {}", if on { "in sight" } else { "out of sight, the layer stays" });
            } else {
                log::info!("Surface: carousel of {serial} {}", if on { "on, to its first layer" } else { "off, back to the base" });
                h.panel_set_layer(&panel, if on { c.layers.first().cloned() } else { None });
            }
            return;
        }
        Act::Group(name) => {
            let state = if h.panel_toggle_group(&name) { "on" } else { "off" };
            h.panel_release_ptt(&format!("group {name} {state}"));
            return;
        }
        Act::Run(f) => f,
    };
    // A receiver's meter: its press went to its next view above, if it is drawn; nothing else does
    // anything.
    if f.meter().is_some() {
        return;
    }
    // A function whose equipment is not there takes no press and no turn; a
    // release goes through as always, and a press on such a PTT key only
    // releases what this panel holds on that transmitter.
    let available = h.available(f);
    if !available && value == InputValue::Press(true) {
        log::info!("Surface: {} not available, press ignored", f.label());
    }
    match gate(available, value, f.ptt_target().is_some()) {
        Gate::Run => {}
        Gate::Release => {
            run_press(h, f, false);
            return;
        }
        Gate::Drop => return,
    }
    note_moved(h, serial, control, value);
    match value {
        InputValue::Press(down) => match f.ptt_target() {
            Some(target) => {
                // A key that became a PTT under the finger does not stop what
                // another key holds; with none held its release lets go as always.
                if down || !h.panel_memory().ptt.held_by_another(serial, control, target) {
                    h.panel_ptt(target, down, available);
                }
                if down && available {
                    h.panel_memory_mut().ptt.hold(serial, control, target);
                }
            }
            None => run_press(h, f, down),
        },
        InputValue::Absolute(frac) => {
            run_absolute(h, f, frac);
            h.panel_memory_mut().steps.set(f, frac, Instant::now());
        }
        InputValue::Relative(steps) => {
            let mut memory = std::mem::take(&mut h.panel_memory_mut().steps);
            memory.turn(h, f, steps, Instant::now());
            h.panel_memory_mut().steps = memory;
        }
    }
}
