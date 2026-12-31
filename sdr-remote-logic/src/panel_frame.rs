// SPDX-License-Identifier: GPL-2.0-or-later
//! One frame of the control surfaces, for every front-end: what a module that comes or goes does,
//! where an input goes, which layer a panel is on and when that changes, and what runs out by itself
//! (a tune asked for, an Ultrabeam frequency chosen, a tuner setting turned, an Amplitec key in use,
//! a group or a layer whose key is gone). Learning a control and the tab the layout is made on are
//! the front-end's: it says where they take an input (`PanelFrameHost`).

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use sdr_remote_surface::mapping::{chain, GroupsOn, SurfaceConfig};
use sdr_remote_surface::masterhub::Module;
use sdr_remote_surface::InputValue;

use crate::panel_input::{self, PanelHost};
use crate::radio_state::{amplitec_keep, BLINK_HALF_MS, TUNE_ASKED_FOR};

/// What a front-end's module threads report.
#[derive(Debug, Clone)]
pub enum PanelEvent {
    /// A module was found and opened. `software_ok` is false when it needs software mode
    /// and did not take it: its keys stay silent.
    Appeared { serial: String, module: Module, software_ok: bool },
    /// A control moved, read while the module had up to output `shown` on it, and each other module
    /// that was open then up to its number in `others` (`panel_shown`).
    Input { serial: String, control: String, value: InputValue, shown: u64, others: Vec<(String, u64)> },
    /// The module is gone (taken off, cable out). Whatever it held must be released.
    Gone { serial: String },
}

/// A front-end whose panels run a frame here: the state it keeps for them, and what only it does.
pub trait PanelFrameHost: PanelHost {
    /// The modules that are there: serial, kind, and whether ThetisLink works its outputs.
    fn panel_modules_mut(&mut self) -> &mut Vec<(String, Module, bool)>;
    /// Tells the layout the kind of a module that came (`SurfaceConfig::know`), so the layout
    /// and the front-end say the same panel for it.
    fn panel_know(&mut self, serial: &str, module: Module);
    /// The USB ports of the MasterHub's modules, the whole way from the computer, for where each
    /// lies on its base (`panel_base`); why not, when the system does not give them.
    fn panel_usb_ports(&self) -> Result<crate::panel_base::Ports, String> {
        crate::panel_base::system_ports()
    }
    /// The layout, and the groups that are on in it.
    fn panel_groups_parts(&mut self) -> (&SurfaceConfig, &mut GroupsOn);
    /// The layer that is on for each panel; a panel on its base has none.
    fn panel_layers(&self) -> &HashMap<String, String>;
    fn panel_layers_mut(&mut self) -> &mut HashMap<String, String>;
    /// Which transmitters a panel keys now: the SDR, radio 1, radio 2.
    fn panel_ptt_on(&mut self) -> [bool; 3];
    /// What was chosen for the screens of a layer being set up (module serial, screen).
    fn panel_setup_choices_mut(&mut self) -> &mut HashMap<(String, String), bool>;
    /// The panels seen since they came, so each starts on its first page once.
    fn panel_started_mut(&mut self) -> &mut HashSet<String>;
    /// A screen without the controls of a PTT is up (the setup wizard): an input only lets go.
    fn panel_screen_without_controls(&self) -> bool;
    /// An input came, for what the front-end shows of the last one.
    fn panel_input_seen(&mut self, serial: &str, control: &str, value: InputValue);
    /// The front-end takes an input before the release of a PTT (a dial that learns); a press that
    /// does not do what the module shows (`counts` false) starts no learning.
    fn panel_dial_learns(&mut self, serial: &str, control: &str, value: InputValue, counts: bool) -> bool;
    /// The front-end takes an input after the release of a PTT (learning, choosing a display):
    /// of `physical`, the control on the module, at `control`, the place of a swipe list it is at
    /// (`panel_input::at_place`). A function is learned on the place, a key on the module's own.
    fn panel_learns(&mut self, serial: &str, physical: &str, control: &str, value: InputValue) -> bool;
    /// A module went: what the front-end does with it besides the panels (a dial that learns).
    fn panel_module_gone(&mut self, serial: &str);
    /// A panel's layer changed: what the front-end does with it besides the panels. `setup` is
    /// the layer whose keys are now to be chosen.
    fn panel_layer_changed(&mut self, panel: &str, setup: Option<&str>);
    /// The loudest level of each source a panel shows, to clear in a new session.
    fn panel_levels_mut(&mut self) -> &mut crate::panel_levels::PanelLevels;
}

/// A new session (`session_generation` moved): what the panels hold of the last one goes, for
/// every front-end. A tune asked for, an Ultrabeam frequency chosen, a tuner setting turned and not
/// yet sent: none of them is for this session, which may be with another station. Nor is a step
/// from the last session's values, a screen's choice, a strip's peak or waterfall
/// (`PanelMemory::new_session`), or the loudest level of the last session. Nor what a panel key
/// holds: the transmitter and which key holds it go together, so a key held into this session
/// stops nothing a key of this session holds.
pub fn new_session(h: &mut impl PanelFrameHost) {
    h.panel_release_ptt("a new session");
    h.panel_memory_mut().new_session();
    h.set_surface_tune_asked_at(None);
    h.set_ub_chosen(None);
    h.set_tuner_edit(None);
    h.set_surface_tuner_turned_at(None);
    h.panel_levels_mut().clear();
}

/// The frame before the inputs: what runs out by itself. Returns how soon a frame is wanted again
/// for what blinks or waits here.
pub fn before_events(h: &mut impl PanelFrameHost) -> Option<Duration> {
    crate::panel_input::file_seen(h);
    // A tune asked for on a panel key counts as tuning until the tuner answers (tunes, or
    // refuses with a timeout or abort), or lapses when it never does.
    if h.surface_tune_asked_at().is_some_and(|t| t.elapsed() >= TUNE_ASKED_FOR) || matches!(h.tuner_state(), 1 | 3 | 4) {
        h.set_surface_tune_asked_at(None);
    }
    start_pages(h);
    // An Ultrabeam frequency being chosen lapses, and blinks until then; a tuner setting turned
    // goes out once it rests.
    if h.ub_chosen().is_some() && h.ub_choice().is_none() {
        log::info!("Surface: the Ultrabeam frequency chosen was not confirmed, it lapsed");
        h.set_ub_chosen(None);
    }
    h.tuner_turned_send(false);
    let wake = (h.ub_chosen().is_some() || h.surface_tuner_turned_at().is_some()).then(|| Duration::from_millis(100));
    // An Amplitec step key's "in use" ends for good once it no longer holds: when the other
    // port comes back to that position later, the key does not go there by itself.
    let (a, b) = (h.amplitec_switch_a(), h.amplitec_switch_b());
    let [held_a, held_b] = h.surface_amplitec_in_use();
    h.set_surface_amplitec_in_use([amplitec_keep(held_a, a, b), amplitec_keep(held_b, b, a)]);
    wake
}

/// One event of a module.
pub fn event(h: &mut impl PanelFrameHost, event: PanelEvent) {
    match event {
        PanelEvent::Appeared { serial, module, software_ok } => {
            let modules = h.panel_modules_mut();
            modules.retain(|m| m.0 != serial);
            modules.push((serial.clone(), module, software_ok));
            h.panel_know(&serial, module);
            h.panel_memory_mut().sent.put_back(&serial);
            h.panel_memory_mut().on_panel.forget(&serial);
            // A module that came again (also after it went) starts its swipe lists at their first place.
            h.panel_memory_mut().swipe.retain(|(s, _), _| *s != serial);
            if !module.own_panel() {
                place_on_the_base(h);
            }
        }
        PanelEvent::Gone { serial } => {
            h.panel_memory_mut().on_panel.forget(&serial);
            let of_the_base = h.panel_modules().iter().any(|m| m.0 == serial && !m.1.own_panel());
            h.panel_modules_mut().retain(|m| m.0 != serial);
            h.panel_module_gone(&serial);
            let (config, groups) = h.panel_groups_parts();
            for name in groups.drop_module(config, &serial) {
                log::info!("Surface: group {name} off, its key is gone");
            }
            h.panel_release_ptt(&format!("{serial} gone"));
            // After the PTT: this asks the system for its USB devices.
            if of_the_base {
                place_on_the_base(h);
            }
        }
        PanelEvent::Input { serial, control, value, shown, others } => {
            // Whatever asks what a module shows (`panel_shown`), asks it as it was when this
            // input was read.
            crate::panel_shown::reading(h, Some(crate::panel_shown::Reading { serial: serial.clone(), shown, others }));
            input(h, serial.clone(), control, value);
            crate::panel_shown::reading(h, None);
        }
    }
}

/// Where each module of the base lies now, said where it changed.
fn place_on_the_base(h: &mut impl PanelFrameHost) {
    let ports = h.panel_usb_ports();
    let modules = h.panel_modules().to_vec();
    let now = crate::panel_base::spots_of(&modules, &ports);
    for line in crate::panel_base::changes(&h.panel_memory_mut().base_spots, &now, &modules, &ports) {
        log::info!("{line}");
    }
    h.panel_memory_mut().base_spots = now;
}

/// An input of a module (`PanelEvent::Input`).
fn input(h: &mut impl PanelFrameHost, serial: String, control: String, value: InputValue) {
    h.panel_input_seen(&serial, &control, value);
    // A swipe moves the layer's swipe list, if it has one, also while learning; every
    // other input of a knob is of the place it is at now.
    let layer = h.surface_layer_of(&serial);
    if let ("swipe", InputValue::Relative(units)) = (control.as_str(), value) {
        if panel_input::swipe(h, &serial, layer.as_deref(), units) {
            return;
        }
    }
    let physical = control;
    let Some(control) = panel_input::at_place(h, &serial, &physical, layer.as_deref()) else {
        // A knob's press at the place of the carousel's knob: no PTT can be there
        // (`n4pro::has_no_release`), so nothing to let go of either. While learning, the
        // learning says why it takes nothing there.
        let press = h.panel_config().carousel_of(&serial).and_then(|c| sdr_remote_surface::mapping::press_of_turn(&c.knob));
        if press.is_some_and(|press| h.panel_learns(&serial, &physical, &press, value)) {
            return;
        }
        log::info!("Surface: {serial} {physical} is at the carousel knob's place; nothing done");
        return;
    };
    if h.panel_screen_without_controls() {
        // The key that held a PTT holds none any more; nothing else is done.
        if matches!(value, InputValue::Press(_)) {
            panel_input::let_go(h, &serial, &control);
        }
        return;
    }
    // Whether this press does what the module shows (`panel_shown::press_unseen`), asked before
    // anything takes it: a press that does not, counts toward no learning either.
    let unseen = crate::panel_shown::press_unseen(h, &serial, &physical, value);
    if h.panel_dial_learns(&serial, &control, value, unseen.is_none()) {
        return;
    }
    // The release of the key that holds a PTT stops it, whatever that key is by now:
    // the layer may have changed under it. A press of it while it still holds one
    // (its release never came) stops that first, and then does what it does now.
    if let InputValue::Press(down) = value {
        if panel_input::let_go(h, &serial, &control) && !down {
            return;
        }
    }
    // A press down whose meaning changed (a swipe, a layer, a group, a meter) waits until the
    // module shows what it does now; what it held is let go of above. It only stops: the PTT the
    // module shows on it and the PTT it is now, of those that are on, are switched off, so a press
    // never leaves a transmitter on that the panel shows it stops, nor one it stops now.
    if let Some(why) = unseen {
        let ptt_on = h.panel_ptt_on();
        let stop = crate::panel_shown::ptt_to_stop(h, &serial, &physical, ptt_on);
        for target in &stop {
            h.panel_ptt(*target, true, false);
        }
        if stop.is_empty() {
            log::info!("Surface: {serial} {physical} pressed before the module showed what it does now ({why}); nothing done");
        } else {
            log::info!(
                "Surface: {serial} {physical} pressed before the module showed what it does now ({why}); it only stops: transmitter {stop:?} switched off"
            );
        }
        return;
    }
    if h.panel_learns(&serial, &physical, &control, value) {
        return;
    }
    panel_input::input(h, &serial, &physical, &control, value);
}

/// The frame after the inputs: groups and layers that lost their key go off. Returns how soon a
/// frame is wanted again for a layer being set up, which blinks.
pub fn after_events(h: &mut impl PanelFrameHost) -> Option<Duration> {
    // A group removed, made again or sharing a knob after a change goes off.
    let (config, groups) = h.panel_groups_parts();
    for name in groups.tidy(config) {
        log::info!("Surface: group {name} off, the groups changed");
    }
    drop_layers_without_key(h);
    any_setup(h).then(|| Duration::from_millis(BLINK_HALF_MS as u64 / 2))
}

/// Whether any panel has a layer being set up.
pub fn any_setup(h: &impl PanelFrameHost) -> bool {
    h.panel_layers().keys().any(|p| h.panel_setup_layer(p).is_some())
}

/// Whether there is a way out of `active` on a panel (`of_panel`): a key of that panel that opens
/// its first layer under the base, or a carousel of it with a layer of it in its list, on a module
/// that is here and switched by a control that is here (a key chosen for it can be on another
/// module). Without one the layer goes off (home). Another panel's key for a layer of the same
/// name is no way out of this one.
pub fn way_out_is_here(config: &SurfaceConfig, active: Option<&str>, present: &[&str], of_panel: &dyn Fn(&str) -> bool) -> bool {
    let here = |m: &str| present.contains(&m) && of_panel(m);
    // A carousel that reaches the layer (`Carousel::reaches`) turns out of it, and while it is off
    // its switch puts it on again: with the module of that switch gone it could not.
    let switch_here = |c: &sdr_remote_surface::mapping::Carousel| c.switched_by().is_some_and(|(m, _)| here(&m));
    let on_a_carousel = active.is_some_and(|l| config.carousels.iter().any(|c| here(&c.module) && switch_here(c) && c.reaches(l)));
    if on_a_carousel {
        return true;
    }
    match chain(active).first() {
        None => true,
        Some(top) => match config.back_key(top, of_panel) {
            Some(b) => here(&b.module),
            None => config.layer_keys.iter().any(|k| k.opens(top) && here(&k.module)),
        },
    }
}

/// A layer whose way out is gone goes off. A layer that is no longer there on its panel (taken out
/// of a carousel while it was on) goes to the layer above it that the panel has, or the base: no
/// change made in it can make it again with what it had.
pub fn drop_layers_without_key(h: &mut impl PanelFrameHost) {
    let gone: Vec<(String, Option<String>)> = h
        .panel_layers()
        .iter()
        .filter(|(p, l)| !h.panel_config().layers_of(&|m| h.surface_panel(m) == **p).contains(*l))
        .map(|(p, l)| (p.clone(), h.panel_config().above_on(l, &|m| h.surface_panel(m) == *p).map(str::to_string)))
        .collect();
    for (panel, above) in gone {
        set_layer(h, &panel, above, ", it is gone");
    }
    let present: Vec<&str> = h.panel_modules().iter().map(|m| m.0.as_str()).collect();
    let lost: Vec<String> = h
        .panel_layers()
        .iter()
        .filter(|(p, l)| !way_out_is_here(h.panel_config(), Some(l.as_str()), &present, &|m| h.surface_panel(m) == **p))
        .map(|(p, _)| p.clone())
        .collect();
    for panel in lost {
        set_layer(h, &panel, None, ", its key is gone");
    }
}

/// A panel starts on the first page of its first swap key, once, when it is first seen; after
/// that the layer that is on is the operator's (home on the tab stays home). A panel taken
/// off is forgotten, so put back it starts there again.
pub fn start_pages(h: &mut impl PanelFrameHost) {
    let panels = h.surface_panels();
    h.panel_started_mut().retain(|p| panels.contains(p));
    for panel in panels {
        if h.panel_started_mut().insert(panel.clone()) {
            let start = h.panel_config().start_layer(&|m| h.surface_panel(m) == panel);
            if start.is_some() {
                set_layer(h, &panel, start, " at start");
            }
        }
    }
}

/// Puts a layer on for a panel, or its base (`None`). `because` ends the line in the log.
pub fn set_layer(h: &mut impl PanelFrameHost, panel: &str, next: Option<String>, because: &str) {
    let now = h.surface_layer_of_panel(panel);
    if next == now {
        return;
    }
    if let Some(left) = h.panel_setup_layer(panel) {
        log::info!("Surface: layer {left} left before its keys were saved; its choices are dropped");
    }
    // The choices of this panel's keys go; another panel's layer being set up keeps its own.
    let units: Vec<(String, String)> = h.panel_setup_choices_mut().keys().cloned().collect();
    let others: Vec<(String, String)> = units.into_iter().filter(|(m, _)| h.surface_panel(m) != panel).collect();
    h.panel_setup_choices_mut().retain(|unit, _| others.contains(unit));
    let why = match (&next, &now) {
        (Some(on), _) => format!("layer {on} on{because}"),
        (None, Some(off)) => format!("layer {off} off{because}"),
        (None, None) => return,
    };
    match &next {
        Some(l) => h.panel_layers_mut().insert(panel.to_string(), l.clone()),
        None => h.panel_layers_mut().remove(panel),
    };
    // The screen or the key that would confirm an Ultrabeam frequency may now be another.
    h.set_ub_chosen(None);
    let setup = h.panel_setup_layer(panel);
    h.panel_layer_changed(panel, setup.as_deref());
    if setup.is_some() {
        h.panel_release_ptt(&why);
    } else {
        let on = h.panel_ptt_on();
        log::info!("Surface: {why}, its PTT stays as it is (thetis={} yaesu1={} yaesu2={})", on[0], on[1], on[2]);
    }
    if let Some(setup) = setup {
        log::info!("Surface: layer {setup} is new: its keys blink until they are chosen and saved");
    }
}
