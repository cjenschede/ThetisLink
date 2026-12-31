// SPDX-License-Identifier: GPL-2.0-or-later
//! What the screens of a control surface show, for every front-end: a key's name, value, colour and
//! picture, the look of an inverse, the dial, the keys of a layer and of a group, and what a screen
//! shows in a layer. A front-end gives what it has (`PanelView`): the layout, the modules that are
//! there, the layers and groups that are on, its pictures and its texts. What is drawn of it is
//! `sdr_remote_surface::render`; when it is sent, and what an input does, is the front-end's.

use std::sync::Arc;
use std::time::{Duration, Instant};

use sdr_remote_surface::mapping::{chain, GroupsOn, Slot, SurfaceConfig};
use sdr_remote_surface::masterhub::{Module, DEVICE};
use sdr_remote_surface::screen::{BarFill, BarMeter, Icon, Mark, ScreenContent, Strip};
use sdr_remote_surface::{ControlKind, RadioFunction};

use crate::radio_names::{rf2k_band_name, RadioNames};
use crate::radio_state::{amplitec_port_b, RadioView, LEVEL_RED, METER_FULL_WATTS};

/// How long a chosen screen shows the value of the control that moved, after it stopped.
pub const SHOW_MOVED_FOR: Duration = Duration::from_secs(5);
/// How long the dial shows the frequency after it was turned, before its meter.
pub const DIAL_FREQUENCY_FOR: Duration = Duration::from_millis(1500);
pub const KEY_OFF: [u8; 3] = [55, 55, 60];
pub const KEY_ON: [u8; 3] = [30, 140, 60];
/// The text on the dial while its inverse is on: grey as `KEY_OFF`, light enough to read.
pub const DIAL_MUTED: [u8; 3] = [140, 140, 150];
pub const KEY_TRANSMIT: [u8; 3] = [190, 30, 30];
pub const KEY_PLAIN: [u8; 3] = [30, 70, 140];
/// A tuner key whose last tune failed, or before any tune.
pub const KEY_NOT_TUNED: [u8; 3] = [190, 30, 30];
/// An Amplitec antenna the other port has: red, less bright than a transmitting key.
pub const KEY_IN_USE: [u8; 3] = [95, 25, 25];
/// A key whose equipment is not there: darker than a switch that is off.
pub const KEY_NOT_AVAILABLE: [u8; 3] = [22, 22, 26];
/// A layer key, its layer off and on: a colour of its own, so it reads as a layer and not as a
/// switch.
pub const LAYER_OFF: [u8; 3] = [70, 30, 110];
pub const LAYER_ON: [u8; 3] = [170, 80, 255];
/// The marks of a strip's meter, as the desktop's: grey, and red over S9.
const STRIP_MARK: [u8; 3] = [160, 160, 160];
const STRIP_MARK_OVER: [u8; 3] = [200, 100, 100];
/// The key of a layer whose keys are being chosen.
pub const LAYER_SETUP: [u8; 3] = [0, 90, 90];

/// Of the controls that moved just now, what each screen shows: `(module, screen, function,
/// moved at)`, of two on one screen the last moved (the first in the list at the same moment),
/// none on a screen that `stays` in sight.
pub fn moved_shown(moved: &[(String, String, RadioFunction, Instant)], stays: impl Fn(&str, &str) -> bool) -> Vec<(String, String, RadioFunction)> {
    let mut shown: Vec<(String, String, RadioFunction)> = Vec::new();
    for (sm, s, f, at) in moved {
        let last = !moved.iter().any(|(m2, s2, _, at2)| m2 == sm && s2 == s && at2 > at);
        if last && !stays(sm, s) && !shown.iter().any(|(m2, s2, _)| m2 == sm && s2 == s) {
            shown.push((sm.clone(), s.clone(), *f));
        }
    }
    shown
}

/// What goes to a dial: there the colour is that of the text, on black, so the grey of a key that is
/// greyed out is a lighter one.
pub fn on_dial(mut content: ScreenContent) -> ScreenContent {
    if content.icon_off {
        content.colour = DIAL_MUTED;
    }
    content
}

/// The text and share of a transmit power bar: watts on the meter's scale for the SDR, the
/// Yaesu's PO meter as a share of its scale (it says no watts). 0 is no reading.
pub fn power_bar(target: u8, watts: f32, po: [u8; 2]) -> (String, f32) {
    let po = match target {
        1 => po[0],
        2 => po[1],
        _ => 0,
    };
    if target == 0 {
        let w = watts.max(0.0);
        (format!("{w:.0} W"), (w / METER_FULL_WATTS).clamp(0.0, 1.0))
    } else if po == 0 {
        // No reading: not keyed yet, or a server that does not send one.
        ("PO".to_string(), 0.0)
    } else {
        let share = po as f32 / 255.0;
        (format!("PO {:.0}%", share * 100.0), share)
    }
}

pub use sdr_remote_surface::masterhub::panel_name;

/// The device name of a module's mapping lines: a panel of its own has its own, else the
/// MasterHub's (also for a module that is not here now).
pub fn device_of(modules: &[(String, Module, bool)], serial: &str) -> &'static str {
    modules.iter().find(|m| m.0 == serial).map_or(DEVICE, |m| m.1.device())
}

/// The last name of a layer, for its key: `Spectrum` of `Audio/Spectrum`.
pub fn layer_title(layer: &str) -> &str {
    layer.rsplit('/').next().unwrap_or(layer)
}

/// The name of the picture of a layer key (and of a swap key's page): the layer's last name.
pub fn layer_picture(layer: &str) -> &str {
    layer_title(layer)
}

/// The name of the picture of a group key: the group's name.
pub fn group_picture(name: &str) -> &str {
    name
}

/// The name of the picture laid over a key with its own text (an inverse) while it is off: the text.
pub fn inverse_picture(text: &str) -> &str {
    text
}

/// The name of the picture a control of `serial` shows of its own in `layer`, in lower case as the
/// icons folder keeps it (`icons/<name>.png`): its own text first (an inverse) on a function that
/// is a switch (`is_switch`; only there the screen shows the text, `own_inverse`), then what is
/// under it - a layer key's layer, a swap key's page that is on, a group key's group, a function's
/// key.
/// `None` for a carousel's knob and a control without a line, which show no picture of their own.
/// Every name of the file's lines is letters, digits, `_` and `-` (and a layer's last name one of
/// those), so the name is always one a file can have.
/// The one rule for what the screens show (`layer_key_content`, `group_key_content`,
/// `inverse_look`, `key_content`) and for a picture put on a control.
pub fn picture_name_of(cfg: &SurfaceConfig, dev: &str, serial: &str, control: &str, layer: Option<&str>, is_switch: &dyn Fn(RadioFunction) -> bool) -> Option<String> {
    let name = match (cfg.inverse_of(dev, serial, control, layer), cfg.slot(dev, serial, control, layer)?) {
        (Some(text), Slot::Function(f)) if is_switch(f) => inverse_picture(text).to_string(),
        (_, Slot::Function(f)) => f.config_key().to_string(),
        // A layer key's layer, and of a swap key the page that is on: as `layer_key_of` says.
        (_, Slot::LayerKey(_) | Slot::Swap(..)) => layer_picture(&cfg.layer_key_of(dev, serial, control, layer)?).to_string(),
        (_, Slot::Group(name)) => group_picture(&name).to_string(),
        (_, Slot::CarouselTurn | Slot::CarouselSwitch) => return None,
    };
    Some(name.to_lowercase())
}

/// Whether the picture of a control of `serial` (`picture_name_of`) is drawn anywhere in `layer`:
/// on its own screen (a key, the dial and its press, by `kind`), on the screen a turning control
/// is shown on (`links`), or, of a press, its own text over the screen its turn is shown on
/// (`muted_by_press`; a press's function is never drawn there, its turn's is). A picture put on
/// any other control would lie in the folder and show nowhere.
pub fn picture_is_shown(cfg: &SurfaceConfig, dev: &str, kind: Module, serial: &str, control: &str, layer: Option<&str>, on: &GroupsOn, is_switch: &dyn Fn(RadioFunction) -> bool) -> bool {
    if crate::panel_input::screen_of(kind, control).is_some() {
        return true;
    }
    let links = cfg.links(dev, layer, on);
    let shown = |c: &str| links.iter().any(|(m, k, _, _)| m == serial && k == c);
    if shown(control) {
        return true;
    }
    let own_text = matches!((cfg.inverse_of(dev, serial, control, layer), cfg.slot(dev, serial, control, layer)), (Some(_), Some(Slot::Function(f))) if is_switch(f));
    own_text && sdr_remote_surface::mapping::turn_of_press(control).is_some_and(|turn| shown(&turn))
}

/// What `screen` of `module` shows while a carousel that is on shows there (its strip's zone, the
/// dial, the key chosen for it): its stops, the base by `base` and the layers by their last names,
/// the one on the way to `active` as the one that is on. `None` where no carousel shows.
pub fn carousel_content(cfg: &SurfaceConfig, module: &str, screen: &str, active: Option<&str>, base: &str) -> Option<ScreenContent> {
    let c = cfg.carousel_shown_on(module, screen)?;
    let active = c.stop_of(active);
    let layers = c.stops().into_iter().map(|l| l.map_or(base, layer_title).to_string()).collect();
    Some(ScreenContent { colour: LAYER_OFF, strip: Some(Strip::Carousel { layers, active }), ..ScreenContent::blank() })
}

/// A front-end with a control surface, as the screens read it.
pub trait PanelView: RadioView {
    /// The layout: what each control does, the layers, the groups.
    fn panel_config(&self) -> &SurfaceConfig;
    /// The modules that are there: serial, kind, and whether ThetisLink works its outputs.
    fn panel_modules(&self) -> &[(String, Module, bool)];
    /// The layer that is on for a panel.
    fn surface_layer_of_panel(&self, panel: &str) -> Option<String>;
    /// The groups that are on.
    fn panel_groups_on(&self) -> &GroupsOn;
    /// The user's picture for a function, and the one with a name (a layer, a group, an inverse's
    /// text).
    fn icon(&self, f: RadioFunction) -> Option<Arc<Icon>>;
    fn icon_named(&self, text: &str) -> Option<Arc<Icon>>;
    /// The types of the two Yaesu radios, as far as they tell them apart.
    fn radio_names(&self) -> RadioNames;
    /// A function's label with a Yaesu by its type.
    fn radio_named(&self, label: &str) -> String {
        self.radio_names().label(label)
    }
    /// "Not available" and "In use", in the language of the screen.
    fn not_available_text(&self) -> String;
    /// The name of the base, on a carousel that has it.
    fn base_text(&self) -> String;
    fn in_use_text(&self) -> String;
    /// A receiver's last spectrum, for a meter that shows it; `None` when the front-end has none of
    /// it for its panels (that meter says it is not available).
    fn spectrum_of(&self, rx: sdr_remote_surface::Receiver) -> Option<crate::panel_spectrum::SpectrumNow<'_>>;

    /// The panels here, in the order their modules came.
    fn surface_panels(&self) -> Vec<String> {
        let mut panels: Vec<String> = Vec::new();
        for (serial, module, _) in self.panel_modules() {
            let p = panel_name(*module, serial);
            if !panels.contains(&p) {
                panels.push(p);
            }
        }
        panels
    }

    /// The panel of a module: a module that is here by its kind, else by the device of its
    /// lines; `None` when nothing says.
    fn surface_panel_known(&self, serial: &str) -> Option<String> {
        if let Some(m) = self.panel_modules().iter().find(|m| m.0 == serial) {
            return Some(panel_name(m.1, serial));
        }
        self.panel_config().panel_by_lines(serial)
    }

    /// The panel of a module, the MasterHub's when nothing says.
    fn surface_panel(&self, serial: &str) -> String {
        self.surface_panel_known(serial).unwrap_or_else(|| DEVICE.to_string())
    }

    /// The layer that is on for a module's panel.
    fn surface_layer_of(&self, serial: &str) -> Option<String> {
        self.surface_layer_of_panel(&self.surface_panel(serial))
    }

    /// Whether a layer that is on shows or turns something of `of`, whose state the server sends
    /// only to who asks (`RadioFunction::state_of`): then the client asks for it, as an open window
    /// does. Only what is in effect counts, on the modules that are here: what a control does, and
    /// what a group shows on a screen, also while the knob that turns it is away.
    fn surface_shows(&self, of: sdr_remote_surface::StateOf) -> bool {
        let cfg = self.panel_config();
        let here = |module: &str| self.panel_modules().iter().any(|m| m.0 == module);
        let device = |module: &str| device_of(self.panel_modules(), module);
        let does = |module: &str, control: &str, f: RadioFunction| {
            here(module) && cfg.turn_function(device(module), module, control, self.surface_layer_of(module).as_deref(), self.panel_groups_on()) == Some(f)
        };
        let shows = |module: &str, screen: &str, f: RadioFunction| {
            here(module)
                && cfg
                    .member_on_screen(device(module), module, screen, self.surface_layer_of(module).as_deref(), self.panel_groups_on())
                    .is_some_and(|m| m.function == f)
        };
        cfg.mappings.iter().filter(|m| m.function.state_of() == Some(of)).any(|m| does(&m.module, &m.control, m.function))
            || cfg
                .groups
                .iter()
                .flat_map(|g| &g.members)
                .filter(|m| m.function.state_of() == Some(of))
                .any(|m| does(&m.knob_module, &m.knob, m.function) || shows(&m.screen_module, &m.screen, m.function))
    }

    /// The dial whose press is the PTT `f` while there is a power to show: that of its transmission,
    /// and for the SDR also that of a Tune, and after the release until there is an S reading to show
    /// instead: while its meter is still in watts (it finishes the transmission), and after that until
    /// the first reading of the receiver that the dial's `turn` tunes.
    fn dial_power_content(&self, f: RadioFunction, turn: Option<RadioFunction>) -> Option<ScreenContent> {
        let target = f.ptt_target()?;
        if self.is_on(f) == Some(true) {
            return Some(self.ptt_power_content(f));
        }
        if target != 0 {
            return None;
        }
        let Some(watts) = self.tune_watts() else {
            let tunes = turn.filter(|t| matches!(t, RadioFunction::VfoATune | RadioFunction::VfoBTune));
            let reading_to_come = self.smeter_after_tx() && tunes.is_some_and(|t| self.channel_dbm(t).is_none());
            return (self.smeter_tx() || reading_to_come).then(|| self.ptt_power_content(f));
        };
        let (value, share) = power_bar(0, watts, [0, 0]);
        Some(ScreenContent { title: "Tune".to_string(), value, bar: Some(share), ..self.ptt_power_content(f) })
    }

    /// A receiver's S reading as the desktop's bar with its held `peak` (dBm); on RX1's the SDR's
    /// power while it transmits, or while another client does (RX2's has no reading then). Shares in
    /// hundredths and whole watts, so a reading that hardly moves sends no new picture.
    fn bar_meter(&self, rx: sdr_remote_surface::Receiver, peak: Option<f32>) -> BarMeter {
        use sdr_remote_core::s_meter::scale;
        let hundredths = |s: f32| (s.clamp(0.0, 1.0) * 100.0).round() / 100.0;
        if rx == sdr_remote_surface::Receiver::Rx1 && (self.smeter_tx() || self.other_tx()) {
            let watts = self.smeter().max(0.0).round();
            let marks = [25, 50, 75, 100]
                .iter()
                .map(|w| Mark { share: *w as f32 / METER_FULL_WATTS, label: format!("{w}W"), below: false, colour: STRIP_MARK })
                .collect();
            let swr = self.thetis_swr_x100();
            let (title, text, fill, text_colour) = if self.other_tx() {
                ("TX", format!("TX in use  {watts:.0} W"), [204, 119, 0], [255, 255, 255])
            } else {
                let text = if swr > 100 { format!("TX  {watts:.0}W  SWR {:.2}", swr as f32 / 100.0) } else { format!("TX  {watts:.0}W") };
                // As the desktop's: orange from SWR 2, red from 3.
                let colour = if swr > 300 { [255, 80, 80] } else if swr > 200 { [255, 170, 40] } else { [255, 255, 255] };
                ("TX", text, [220, 30, 30], colour)
            };
            BarMeter { title: self.radio_named(title), text, text_colour, share: hundredths(watts / METER_FULL_WATTS), peak: None, fill: BarFill::One(fill), marks }
        } else {
            let reading = crate::panel_spectrum::reading_of(rx).unwrap_or(RadioFunction::VfoATune);
            let marks = scale::ticks()
                .iter()
                .map(|t| Mark { share: t.share, label: t.label.to_string(), below: t.over_s9, colour: if t.over_s9 { STRIP_MARK_OVER } else { STRIP_MARK } })
                .collect();
            let dbm = self.channel_dbm(reading);
            BarMeter {
                title: self.radio_named(rx.name()),
                text: dbm.map(sdr_remote_core::s_meter::text).unwrap_or_default(),
                text_colour: [255, 255, 255],
                share: dbm.map_or(0.0, |d| hundredths(scale::share_of_dbm(d))),
                peak: peak.filter(|_| dbm.is_some()).map(|p| hundredths(scale::share_of_dbm(p))),
                fill: BarFill::GreenRed { red_from: scale::S9_SHARE },
                marks,
            }
        }
    }

    /// The dial while its press transmits: the transmitter's power as a bar.
    fn ptt_power_content(&self, f: RadioFunction) -> ScreenContent {
        let target = f.ptt_target().unwrap_or(0);
        let watts = if self.smeter_tx() { self.smeter() } else { 0.0 };
        let (value, share) = power_bar(target, watts, [self.yaesu_po(), self.yaesu2_po()]);
        ScreenContent { title: self.radio_named(f.label()), value, colour: KEY_TRANSMIT, bar: Some(share), bar_red_from: None, frame: None, icon: None, icon_off: false, overlay: None, value_first: false, strip: None, meter: None }
    }

    /// What a key shows for its function: the name, the value, the state as the colour.
    fn key_content(&self, f: RadioFunction) -> ScreenContent {
        let on = self.is_on(f);
        // Equipment that is not there: the same picture on every screen, as TL takes away its
        // own buttons and windows. A PTT that still transmits keeps its colour.
        if !self.available(f) && !(f.ptt_target().is_some() && on == Some(true)) {
            return ScreenContent {
                title: self.not_available_text(),
                value: String::new(),
                colour: KEY_NOT_AVAILABLE,
                bar: None,
                bar_red_from: None,
                frame: None,
                icon: None,
                icon_off: false,
                overlay: None,
                value_first: false,
                strip: None,
                meter: None,
            };
        }
        // An Ultrabeam frequency being chosen blinks: nothing moves until it is confirmed.
        if (f.chooses_ultrabeam() || f == RadioFunction::UltrabeamGo) && self.ub_choice_dark() {
            return ScreenContent::blank();
        }
        // A tuner or antenna key that cannot be pressed now is greyed out.
        let greyed = match f {
            RadioFunction::Rf2kTunerBypass | RadioFunction::Rf2kTunerReset | RadioFunction::Rf2kTunerStore => !self.rf2k_tuner_key_usable(f),
            _ if f.rf2k_antenna().is_some() || f == RadioFunction::Rf2kAntToggle => !self.rf2k_antenna_usable(),
            _ if f.equipment() == sdr_remote_surface::Equipment::Amplitec => !self.amplitec_port_usable(amplitec_port_b(f)),
            _ => false,
        };
        let level = self.level_shown(f);
        let mic = level.is_some_and(|l| l.mic);
        let colour = match on {
            _ if greyed => KEY_OFF,
            _ if mic => KEY_TRANSMIT,
            Some(true) if f.ptt_target().is_some() => KEY_TRANSMIT,
            // A fault to reset: red, as the devices tab shows it.
            Some(true) if f == RadioFunction::Rf2kErrorReset => KEY_TRANSMIT,
            Some(true) => KEY_ON,
            Some(false) if f == RadioFunction::TunerTune => KEY_NOT_TUNED,
            None if f == RadioFunction::TunerTune => KEY_OFF,
            Some(false) => KEY_OFF,
            None => KEY_PLAIN,
        };
        // An antenna the other Amplitec port has: dim red, said so above its name (a press goes
        // as on the devices tab).
        // A step key that came to the other port's antenna stays on it and says so, as an
        // antenna key does.
        let step_in_use = match f {
            RadioFunction::AmplitecAStep => self.amplitec_step_in_use(true).map(|p| self.amplitec_port_text('A', 0, p)),
            RadioFunction::AmplitecBStep => self.amplitec_step_in_use(false).map(|p| self.amplitec_port_text('B', 6, p)),
            _ => None,
        };
        if self.amplitec_in_use(f) || step_in_use.is_some() {
            return ScreenContent {
                title: self.in_use_text(),
                value: step_in_use.unwrap_or_else(|| self.amplitec_in_use_text(f)),
                colour: KEY_IN_USE,
                bar: None,
                bar_red_from: None,
                frame: None,
                icon: None,
                icon_off: false,
                overlay: None,
                value_first: false,
                strip: None,
                meter: None,
            };
        }
        let value = self.value_text(f).unwrap_or_default();
        let level = level.map(|l| l.bar);
        let bar = if f.default_control() == ControlKind::Absolute { self.position(f) } else { level };
        let icon = self.icon(f);
        // With a picture: without the make, and a key of one mode has that mode large.
        // Before its radio said which mode it is in, the AM key says AM.
        let of_mode = f.mode().and_then(|(radio, mode)| f.mode_label(if self.heard(f) { self.mode_of_radio(radio) } else { mode }));
        let (title, value, value_first) = match (icon.is_some(), of_mode) {
            (true, Some((what, mode))) if value.is_empty() => (what.to_string(), mode.to_string(), true),
            (false, Some((what, mode))) => (format!("{what} {mode}"), value, false),
            (true, _) => (f.short_label().to_string(), value, false),
            (false, _) => (f.label().to_string(), value, false),
        };
        // A receiver's level that is the microphone's now says so.
        let title = match title.strip_suffix("Level") {
            Some(whose) if mic => format!("{whose}Mic"),
            _ => title,
        };
        // The RF2K-S frequency has its band as the title.
        let title = match (f, icon.is_some()) {
            (RadioFunction::Rf2kShowFrequency, with) if self.rf2k_frequency_khz() > 0 => {
                let band = rf2k_band_name(self.rf2k_band());
                if with { band.to_string() } else { format!("RF2K-S {band}") }
            }
            _ => self.radio_named(&title),
        };
        // The chosen tuner's name has the two lines of the title, and its antenna goes below it.
        let (title, value) = match self.tuner_chosen() {
            Some(t) if f == RadioFunction::TunerSelect => (t.name(), t.position.map_or(String::new(), |antenna| format!("ant {antenna}"))),
            _ => (title, value),
        };
        // A window key with its picture, which says what it is: only whose window, large over it.
        let (title, value, value_first) = match title.strip_suffix(" Window") {
            Some(name) if icon.is_some() && self.window_open(f).is_some() => (String::new(), name.to_string(), true),
            _ => (title, value, value_first),
        };
        ScreenContent { title, value, colour, bar, bar_red_from: level.map(|_| LEVEL_RED), frame: None, icon, icon_off: greyed, overlay: None, value_first, strip: None, meter: None }
    }

    /// What the dial shows for its function. A tuning dial shows the frequency while it
    /// turns and the S reading of its receiver when it rests.
    fn dial_content(&self, f: RadioFunction, moved: Option<Instant>) -> ScreenContent {
        let mut c = self.key_content(f);
        if !self.available(f) {
            return c;
        }
        let resting = moved.map_or(true, |t| t.elapsed() > DIAL_FREQUENCY_FOR);
        if resting {
            if let Some(dbm) = self.channel_dbm(f) {
                use sdr_remote_core::s_meter::scale;
                c.value = sdr_remote_core::s_meter::text(dbm);
                c.bar = Some(scale::share_of_dbm(dbm));
                c.bar_red_from = Some(scale::S9_SHARE);
            }
        }
        c
    }

    /// What a layer key on module `serial` shows: the layer's last name, lit while it is on the way
    /// to the layer that is on for that module's panel, in the setup colour while that layer's keys
    /// are being chosen there; with the user's picture of that last name. The same name can be a
    /// layer of another panel too: its key shows that panel's.
    fn layer_key_content(&self, layer: &str, serial: &str) -> ScreenContent {
        let panel = self.surface_panel(serial);
        let active = self.surface_layer_of_panel(&panel);
        let active = active.as_deref();
        let on = chain(active).contains(&layer);
        let setup = on && active == Some(layer) && !self.panel_config().is_ready(Some(layer), &|m| self.surface_panel(m) == panel);
        ScreenContent {
            title: layer_title(layer).to_string(),
            value: if setup { "SETUP".to_string() } else if on { "ON".to_string() } else { String::new() },
            colour: if setup { LAYER_SETUP } else if on { LAYER_ON } else { LAYER_OFF },
            bar: None,
            bar_red_from: None,
            frame: None,
            icon: self.icon_named(layer_picture(layer)),
            icon_off: false,
            overlay: None,
            value_first: false,
            strip: None,
            meter: None,
        }
    }

    /// What a group key shows: the group's name, lit while it is on, and the user's picture of that
    /// name.
    fn group_key_content(&self, name: &str) -> ScreenContent {
        let on = self.panel_groups_on().is_on(name);
        ScreenContent {
            title: name.to_string(),
            value: if on { "ON".to_string() } else { String::new() },
            colour: if on { KEY_ON } else { KEY_OFF },
            bar: None,
            bar_red_from: None,
            frame: None,
            icon: self.icon_named(group_picture(name)),
            icon_off: false,
            overlay: None,
            value_first: false,
            strip: None,
            meter: None,
        }
    }

    /// Where each turning control shows in `layer`, as (control module, control, screen module,
    /// screen): its own screen, or while it works in a group only its member's screen.
    fn surface_links(&self, layer: Option<&str>) -> Vec<(String, String, String, String)> {
        // One device for all: it is only used to see whether a group's key is its key in the
        // layer, and a group key has no device.
        self.panel_config().links(DEVICE, layer, self.panel_groups_on())
    }

    /// What a screen shows in `layer` without anything moving: the member of a group that is on
    /// and shows here, else its control's function, layer key or group key, else what a control
    /// shown on it does now, else nothing. Also for the keys to choose in a layer being set up
    /// (from the layer above).
    fn screen_content_at(&self, serial: &str, screen: &str, layer: Option<&str>) -> ScreenContent {
        let cfg = self.panel_config();
        let dev = device_of(self.panel_modules(), serial);
        if let Some(m) = cfg.member_on_screen(dev, serial, screen, layer, self.panel_groups_on()) {
            return self.key_content(m.function);
        }
        for c in &sdr_remote_surface::mapping::controls_of_screen(screen) {
            match cfg.slot(dev, serial, c, layer) {
                Some(Slot::Function(f)) => {
                    // A key with an inverse shows the control shown on it, if there is one: a
                    // volume knob's screen is then its mute key too. Not for a function without
                    // an on and off, nor over an antenna the other port has.
                    let shown = (*c != "dial"
                        && self.available(f)
                        && self.is_switch(f)
                        && !self.amplitec_in_use(f)
                        && cfg.inverse_of(dev, serial, c, layer).is_some())
                        .then(|| self.turn_shown_on(serial, screen, layer))
                        .flatten()
                        .map(|(_, _, _, turns)| turns)
                        .filter(|&turns| self.available(turns));
                    let mut content = self.key_content(shown.unwrap_or(f));
                    self.own_inverse(dev, serial, c, layer, f, &mut content);
                    if let Some(text) = self.muted_by_press(dev, serial, c, layer, f) {
                        self.inverse_look(&mut content, &text);
                    }
                    return content;
                }
                Some(Slot::LayerKey(t)) => return self.layer_key_content(&t, serial),
                // A swap key shows the page that is on, else its first.
                Some(Slot::Swap(first, second)) => return self.layer_key_content(sdr_remote_surface::mapping::swap_page_shown(layer, &first, &second), serial),
                Some(Slot::Group(name)) => return self.group_key_content(&name),
                // A knob and its press, never a screen.
                Some(Slot::CarouselTurn) | Some(Slot::CarouselSwitch) | None => {}
            }
        }
        self.turn_shown_on(serial, screen, layer)
            .map(|(dev, m, c, f)| {
                let mut content = self.key_content(f);
                if let Some(text) = self.muted_by_press(dev, &m, &c, layer, f) {
                    self.inverse_look(&mut content, &text);
                }
                content
            })
            .or_else(|| self.press_of_place_on(dev, serial, screen, layer))
            .unwrap_or_else(ScreenContent::blank)
    }

    /// The zone of a place of a swipe list with nothing of its own shows the function on that
    /// place's press, with its state, as a key does: so a press is in sight wherever it went.
    fn press_of_place_on(&self, dev: &str, serial: &str, screen: &str, layer: Option<&str>) -> Option<ScreenContent> {
        let press = format!("knobpress{}", screen.strip_prefix("strip")?);
        let cfg = self.panel_config();
        if !cfg.is_list_place(serial, &press, layer) {
            return None;
        }
        let Some(Slot::Function(f)) = cfg.slot(dev, serial, &press, layer) else { return None };
        let mut content = self.key_content(f);
        self.own_inverse(dev, serial, &press, layer, f, &mut content);
        Some(content)
    }

    /// The turning control shown on a screen and what it does now, as (device, module, control,
    /// function); the first on a module of the screen's panel that is there and does something.
    fn turn_shown_on(&self, serial: &str, screen: &str, layer: Option<&str>) -> Option<(&'static str, String, String, RadioFunction)> {
        let panel = self.surface_panel(serial);
        let there = |m: &str| self.panel_modules().iter().any(|x| x.0 == m) && self.surface_panel(m) == panel;
        self.surface_links(layer).into_iter().filter(|(m, _, sm, s)| sm == serial && s == screen && there(m)).find_map(|(m, c, _, _)| {
            let dev = device_of(self.panel_modules(), &m);
            self.panel_config().turn_function(dev, &m, &c, layer, self.panel_groups_on()).map(|f| (dev, m, c, f))
        })
    }

    /// What the dial shows for the function of its turn or its press (`control`): as
    /// `dial_content`, the other way round with its own inverse, and with its press's inverse
    /// look while that press is off - not while it turns, when it shows what it turns.
    fn dial_screen(&self, dev: &str, serial: &str, control: &str, layer: Option<&str>, f: RadioFunction, moved: Option<Instant>) -> ScreenContent {
        let mut content = self.dial_content(f, moved);
        self.own_inverse(dev, serial, control, layer, f, &mut content);
        let turning = moved.is_some_and(|t| t.elapsed() < SHOW_MOVED_FOR);
        if let Some(text) = self.muted_by_press(dev, serial, control, layer, f).filter(|_| !turning) {
            self.inverse_look(&mut content, &text);
        }
        content
    }

    /// A control's own function with its inverse, if it has one there: the inverse's look while
    /// the function is off; while it is on as without.
    fn own_inverse(&self, dev: &str, module: &str, control: &str, layer: Option<&str>, f: RadioFunction, content: &mut ScreenContent) {
        let Some(text) = self.panel_config().inverse_of(dev, module, control, layer) else { return };
        if !self.available(f) || self.amplitec_in_use(f) {
            return;
        }
        if self.is_on(f) == Some(false) {
            self.inverse_look(content, text);
        }
    }

    /// The inverse text of a turning control's press while that press is in its other state
    /// (its function off): its screen then shows the inverse's look over the turn's function
    /// `turns`, where that is there. Only over the turn's own function: in a group it does
    /// another, which the press says nothing about.
    fn muted_by_press(&self, dev: &str, module: &str, turn: &str, layer: Option<&str>, turns: RadioFunction) -> Option<String> {
        if !self.available(turns) {
            return None;
        }
        let press = sdr_remote_surface::mapping::press_of_turn(turn)?;
        let cfg = self.panel_config();
        if cfg.function_of(dev, module, turn, layer) != Some(turns) {
            return None;
        }
        let f = cfg.function_of(dev, module, &press, layer)?;
        let text = cfg.inverse_of(dev, module, &press, layer)?;
        (self.available(f) && self.is_on(f) == Some(false)).then(|| text.to_string())
    }

    /// The look of an inverse that is on: grey, its text in place of the value, the picture greyed out
    /// and the picture named as the text (`icons/mute.png` for `MUTE`) half see-through over it.
    /// A key of one mode has its mode in the value: that goes back to the title.
    fn inverse_look(&self, content: &mut ScreenContent, text: &str) {
        if content.value_first {
            content.title = format!("{} {}", content.title, content.value).trim_start().to_string();
        }
        content.colour = KEY_OFF;
        content.value = text.to_string();
        content.value_first = false;
        content.bar = None;
        content.bar_red_from = None;
        content.icon_off = true;
        content.overlay = self.icon_named(inverse_picture(text));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sdr_remote_core::tuner_settings::TunerLive;

    /// A front-end of nothing but its fields at their start and a layout: what a second front-end
    /// (the app) gives, without the desktop.
    #[derive(Default)]
    struct Bare {
        there: bool,
        rx1_on: bool,
        volume: f32,
        tx: bool,
        meter: f32,
        po: [u8; 2],
        config: SurfaceConfig,
        modules: Vec<(String, Module, bool)>,
        layer: Option<String>,
        groups: GroupsOn,
        level: f32,
        mic: [f32; 3],
        ptt: bool,
        radio_ptt: [bool; 2],
        radios: bool,
        tune: Option<f32>,
        after_tx: bool,
        rx2_meter: f32,
        levels: crate::panel_levels::PanelLevels,
        names: [Option<&'static str>; 2],
    }

    macro_rules! bare_getters {
        ($(($get:ident $(, $set:ident)?): $t:ty),* $(,)?) => {
            $(
                fn $get(&self) -> $t {
                    let given: Option<$t> = match stringify!($get) {
                        "connected" | "thetis_configured" | "power_on" => of(&self.there),
                        "rx1_enabled" => of(&self.rx1_on),
                        "vfo_a_volume" => of(&self.volume),
                        "smeter_tx" => of(&self.tx),
                        "smeter_after_tx" => of(&self.after_tx),
                        "rx2_smeter" => of(&self.rx2_meter),
                        "rx2_present" => of(&self.there),
                        "ptt" => of(&self.ptt),
                        "yaesu_ptt_last_sent" => of(&self.radio_ptt),
                        "tune_watts" => of(&self.tune),
                        "yaesu_connected" | "yaesu2_connected" => of(&self.radios),
                        "smeter" => of(&self.meter),
                        "yaesu_po" => of(&self.po[0]),
                        "yaesu2_po" => of(&self.po[1]),
                        _ => None,
                    };
                    given.unwrap_or_default()
                }
            )*
        };
    }

    fn of<T: Copy + 'static>(v: &dyn std::any::Any) -> Option<T> {
        v.downcast_ref::<T>().copied()
    }

    impl RadioView for Bare {
        crate::with_radio_host_fields!(bare_getters);
        crate::with_radio_view_fields!(bare_getters);
        fn tuners_live(&self) -> &[TunerLive] {
            &[]
        }
        fn tuner_choice(&self) -> Option<&(u8, String)> {
            None
        }
        fn rf2k_tuner_setup(&self) -> &str {
            ""
        }
        fn amplitec_labels(&self) -> &str {
            ""
        }
        fn window_open(&self, _: RadioFunction) -> Option<bool> {
            None
        }
        fn window_usable(&self, _: RadioFunction) -> Option<bool> {
            None
        }
        fn record_usable(&self) -> bool {
            false
        }
        fn play_usable(&self) -> bool {
            false
        }
        fn source_level(&self, f: RadioFunction) -> Option<f32> {
            crate::panel_levels::LEVELS.contains(&f).then_some(self.level)
        }
        fn mic_level(&self, target: u8) -> f32 {
            self.mic[target as usize]
        }
        fn panel_levels(&self) -> &crate::panel_levels::PanelLevels {
            &self.levels
        }
        fn view_span_hz(&self, _: bool) -> f64 {
            0.0
        }
        fn vrx_view_span_hz(&self, _: u8) -> f64 {
            0.0
        }
        fn normal_text(&self) -> String {
            String::new()
        }
    }

    impl PanelView for Bare {
        fn panel_config(&self) -> &SurfaceConfig {
            &self.config
        }
        fn panel_modules(&self) -> &[(String, Module, bool)] {
            &self.modules
        }
        fn surface_layer_of_panel(&self, _: &str) -> Option<String> {
            self.layer.clone()
        }
        fn panel_groups_on(&self) -> &GroupsOn {
            &self.groups
        }
        fn icon(&self, _: RadioFunction) -> Option<Arc<Icon>> {
            None
        }
        fn icon_named(&self, _: &str) -> Option<Arc<Icon>> {
            None
        }
        fn radio_names(&self) -> RadioNames {
            RadioNames::of(self.names)
        }
        fn not_available_text(&self) -> String {
            "away".to_string()
        }
        fn spectrum_of(&self, _: sdr_remote_surface::Receiver) -> Option<crate::panel_spectrum::SpectrumNow<'_>> {
            None
        }
        fn base_text(&self) -> String {
            "Base".to_string()
        }
        fn in_use_text(&self) -> String {
            "taken".to_string()
        }
    }

    /// A level key and a radio's name on a front-end that is not the desktop: the bar and the number
    /// from the levels taken in, "--" for a source that is off, and the type of a radio only where it
    /// tells the two apart. Twice.
    #[test]
    fn another_front_end_shows_levels_and_radio_names_the_same() {
        use RadioFunction::*;
        let start = std::time::Instant::now();
        let mut app = Bare { there: true, rx1_on: true, ..Default::default() };
        for pass in 0..2u64 {
            let at = |ms: u64| start + std::time::Duration::from_millis(pass * 10_000 + ms);
            for (ms, level) in [(0, 0.1), (310, 0.5), (620, 0.1)] {
                app.level = level;
                let mut levels = std::mem::take(&mut app.levels);
                levels.take(|f| app.panel_level(f), at(ms));
                app.levels = levels;
            }
            let shown = app.key_content(Rx1Level);
            assert_eq!(shown.value, crate::radio_state::level_text(0.5), "pass {pass}: the number holds");
            assert!((shown.bar.unwrap() - 0.1).abs() < 0.001, "pass {pass}: the bar is at the level");
            assert_eq!((app.levels.len(), app.audio_level(Rx2Level), app.audio_level(Ptt)), (2, None, None), "pass {pass}: the microphone and RX1");
            assert_eq!(app.value_text(Rx2Level).as_deref(), Some("--"), "pass {pass}: off");
            app.names = [Some("FT991A"), Some("FTX-1")];
            assert_eq!((app.radio_named("Radio1 PTT"), app.radio_named("Radio2 PTT"), app.radio_named("PTT")), ("FT991A PTT".into(), "FTX-1 PTT".into(), "PTT".into()));
            app.names = [Some("FTX-1"), Some("FTX-1")];
            assert_eq!(app.radio_named("Radio2 PTT"), "Radio2 PTT", "pass {pass}: one type twice");
        }
    }

    /// While this client transmits, the level of that transmitter's receiver is the microphone as it
    /// goes there, in red and named so, also with that audio off; the others stay as they are, and the
    /// loudest of the one is never the number of the other. With two on, both. Twice.
    #[test]
    fn the_level_of_the_radio_that_transmits_is_the_microphone() {
        use RadioFunction::*;
        let mut app = Bare { there: true, radios: true, rx1_on: true, level: 0.9, mic: [0.2, 0.3, 0.4], ..Default::default() };
        let now = std::time::Instant::now();
        fn take(app: &mut Bare, now: std::time::Instant) {
            let mut levels = std::mem::take(&mut app.levels);
            levels.take(|f| app.panel_level(f), now);
            app.levels = levels;
        }
        let text = |level| crate::radio_state::level_text(level);
        for pass in 0..2 {
            app.level = 0.9;
            take(&mut app, now);
            let rest = app.key_content(Rx1Level);
            assert_eq!((rest.title.as_str(), rest.value, rest.colour), ("RX1 Level", text(0.9), KEY_PLAIN), "pass {pass}");
            for (on, f, title, mic) in [(0usize, Rx1Level, "RX1 Mic", 0.2), (1, Radio1Level, "Radio1 Mic", 0.3), (2, Radio2Level, "Radio2 Mic", 0.4)] {
                app.ptt = on == 0;
                app.radio_ptt = [on == 1, on == 2];
                take(&mut app, now);
                let shown = app.key_content(f);
                assert_eq!((shown.title.as_str(), shown.value, shown.colour), (title, text(mic), KEY_TRANSMIT), "pass {pass}");
                assert!((shown.bar.unwrap() - mic).abs() < 0.001, "pass {pass}: at once");
                assert_eq!(shown.bar_red_from, Some(LEVEL_RED));
                assert_eq!(app.levels.len(), if on == 0 { 2 } else { 3 }, "pass {pass}: the microphone key, RX1 and the radio");
                for other in [Rx1Level, Radio1Level, Radio2Level, Rx2Level, Vrx1Level].into_iter().filter(|o| *o != f) {
                    assert_ne!(app.key_content(other).colour, KEY_TRANSMIT, "pass {pass}: {other:?} with {f:?}");
                }
                assert_eq!((app.audio_level(Rx1Level), app.audio_level(Radio1Level)), (Some(0.9), None), "pass {pass}: the server tab keeps the receiver's own");
            }
            app.ptt = true;
            app.radio_ptt = [false, true];
            take(&mut app, now);
            assert_eq!([Rx1Level, Radio1Level, Radio2Level].map(|f| app.value_text(f).unwrap()), [text(0.2), "--".to_string(), text(0.4)], "pass {pass}: two at once");
            app.rx1_on = false;
            assert_eq!(app.key_content(Rx1Level).title, "RX1 Mic", "pass {pass}: with its audio off");
            app.rx1_on = true;
            (app.ptt, app.radio_ptt, app.level) = (false, [false; 2], 0.1);
            assert_eq!(app.key_content(Rx1Level).value, text(0.1), "pass {pass}: released, before the levels are taken in again");
            take(&mut app, now);
            assert_eq!(app.key_content(Rx1Level).value, text(0.1), "pass {pass}: not the microphone's loudest");
            app.levels.clear();
        }
    }

    /// The dial of the SDR through an over and after it: its power until its meter is no longer in
    /// watts, then the S reading, without the frequency in between; a Tune by its own name, also right
    /// after an over. The dial of a radio has none of that. Twice.
    #[test]
    fn the_dial_goes_from_the_power_to_the_s_reading() {
        let mut app = Bare { there: true, ..Default::default() };
        let at = |app: &Bare, f| app.dial_power_content(f, Some(RadioFunction::VfoATune)).map(|c| (c.title, c.value));
        let says = |title: &str, value: &str| Some((title.to_string(), value.to_string()));
        let ptt = RadioFunction::Ptt;
        for pass in 0..2 {
            (app.ptt, app.tx, app.meter) = (false, false, -73.0);
            assert_eq!(at(&app, ptt), None, "pass {pass}: at rest");
            (app.ptt, app.tx, app.meter) = (true, true, 80.0);
            assert_eq!(at(&app, ptt), says("SDR PTT", "80 W"), "pass {pass}");
            app.ptt = false;
            assert_eq!(app.channel_dbm(RadioFunction::VfoATune), None, "pass {pass}: no S reading yet");
            assert_eq!(at(&app, ptt), says("SDR PTT", "80 W"), "pass {pass}: released, it finishes");
            assert_eq!(at(&app, RadioFunction::YaesuPtt), None, "pass {pass}: not on the dial of a radio");
            app.tune = Some(50.0);
            assert_eq!(at(&app, ptt), says("Tune", "50 W"), "pass {pass}");
            assert_eq!(at(&app, RadioFunction::YaesuPtt), None, "pass {pass}");
            (app.tune, app.tx, app.meter) = (None, false, -73.0);
            assert_eq!(at(&app, ptt), None, "pass {pass}");
            assert_eq!(app.channel_dbm(RadioFunction::VfoATune), Some(-73.0), "pass {pass}: the S reading at once");
            // The server has no reading yet: still the power, 0 now, and not for a dial that does not
            // show that reading, nor once it should have come.
            (app.after_tx, app.meter) = (true, -200.0);
            assert_eq!(at(&app, ptt), says("SDR PTT", "0 W"), "pass {pass}: until the first reading");
            assert_eq!(at(&app, RadioFunction::YaesuPtt), None, "pass {pass}");
            for turn in [None, Some(RadioFunction::VfoAVolume), Some(RadioFunction::Radio1Tune)] {
                assert!(app.dial_power_content(ptt, turn).is_none(), "pass {pass}: {turn:?}");
            }
            app.meter = -90.0;
            assert_eq!(at(&app, ptt), None, "pass {pass}: the reading is there");
            app.meter = -200.0;
            app.after_tx = false;
            assert_eq!(at(&app, ptt), None, "pass {pass}: no reading at all, the frequency");
            app.radio_ptt = [true, false];
            assert_eq!(at(&app, RadioFunction::YaesuPtt), says("Radio1 PTT", "PO"), "pass {pass}");
            app.radio_ptt = [false; 2];
        }
    }

    /// The dial while its press transmits: the watts of the SDR only while its meter is one of
    /// transmitting, and of each Yaesu its own meter. Twice, on and off.
    #[test]
    fn the_power_on_the_dial_is_of_its_own_transmitter() {
        let mut app = Bare { meter: 42.0, po: [51, 204], ..Default::default() };
        for _ in 0..2 {
            for (tx, sdr) in [(true, "42 W"), (false, "0 W")] {
                app.tx = tx;
                let shown = [RadioFunction::Ptt, RadioFunction::YaesuPtt, RadioFunction::Radio2Ptt].map(|f| app.ptt_power_content(f).value);
                assert_eq!(shown, [sdr, "PO 20%", "PO 80%"], "{tx}");
            }
        }
    }

    /// A module that is away belongs to the panel its lines name; one that nothing names to none,
    /// and is taken as the MasterHub's.
    #[test]
    fn a_module_that_is_away_keeps_its_panel() {
        let (config, _) = SurfaceConfig::parse("streonor:S1:key0:ptt\nmasterhub:P1:key0:ptt\n");
        let mut app = Bare { config, ..Default::default() };
        for here in [false, true, false] {
            app.modules = if here { vec![("S1".into(), Module::StreonorS6, true), ("P1".into(), Module::Keypad, true)] } else { Vec::new() };
            assert_eq!([app.surface_panel_known("S1"), app.surface_panel_known("P1"), app.surface_panel_known("X1")], [Some("streonor:S1".into()), Some("masterhub".into()), None], "{here}");
            assert_eq!(app.surface_panel("X1"), "masterhub");
        }
    }

    /// An S6 on a front-end that is not the desktop: the volume knob on its key, MUTE over it while
    /// its press is off, "not available" in that front-end's words while the link is gone, and the
    /// keys of a layer. Round twice, as a link that drops and comes back.
    #[test]
    fn a_front_end_without_the_desktop_shows_its_panel() {
        let layout = "streonor:S1:knob1:vfo_a_volume\nstreonor:S1:knobpress1:rx1_audio\ninverse:S1:knobpress1:MUTE\n\
                      display:S1:knob1:S1:key4\nlayerkey:S1:key0:Tools\nin:Tools:streonor:S1:key1:rx1_audio\nready:Tools\n";
        let (config, unread) = SurfaceConfig::parse(layout);
        assert!(unread.is_empty(), "{unread:?}");
        let mut app = Bare { config, volume: 0.5, modules: vec![("S1".into(), Module::StreonorS6, true)], ..Default::default() };
        for _ in 0..2 {
            let show = |app: &Bare, screen: &str| {
                let c = app.screen_content_at("S1", screen, app.layer.as_deref());
                (c.title, c.value, c.colour)
            };
            (app.there, app.rx1_on, app.layer) = (true, true, None);
            let (title, value, colour) = show(&app, "key4");
            assert_eq!((title.as_str(), colour), ("RX1 Volume", KEY_PLAIN));
            assert!(value.ends_with('%'), "{value}");
            app.rx1_on = false;
            assert_eq!(show(&app, "key4"), ("RX1 Volume".into(), "MUTE".into(), KEY_OFF));
            assert_eq!(show(&app, "key0"), ("Tools".into(), String::new(), LAYER_OFF));
            app.layer = Some("Tools".into());
            assert_eq!(show(&app, "key0"), ("Tools".into(), "ON".into(), LAYER_ON));
            assert_eq!(show(&app, "key1").2, KEY_OFF);
            app.there = false;
            assert_eq!(show(&app, "key1"), ("away".into(), String::new(), KEY_NOT_AVAILABLE));
        }
    }

    /// Of two that moved on one screen the last moved shows, also when it is later in the list
    /// and the other way round; at the same moment the first; never on a screen that stays.
    #[test]
    fn the_last_moved_shows_and_a_key_that_stays_is_left() {
        use sdr_remote_surface::RadioFunction::{Drive, MasterVolume, RefLevel};
        let t0 = std::time::Instant::now();
        let t1 = t0 + std::time::Duration::from_millis(300);
        let m = |s: &str, f, at| ("P1".to_string(), s.to_string(), f, at);
        let none = |_: &str, _: &str| false;
        let ends = |v: Vec<(String, String, sdr_remote_surface::RadioFunction)>| v.into_iter().map(|x| (x.1, x.2)).collect::<Vec<_>>();
        assert_eq!(ends(moved_shown(&[m("key4", Drive, t0), m("key4", RefLevel, t1)], none)), [("key4".to_string(), RefLevel)]);
        assert_eq!(ends(moved_shown(&[m("key4", RefLevel, t1), m("key4", Drive, t0)], none)), [("key4".to_string(), RefLevel)]);
        assert_eq!(ends(moved_shown(&[m("key4", Drive, t0), m("key4", RefLevel, t0)], none)), [("key4".to_string(), Drive)]);
        let stays = |_: &str, s: &str| s == "key2";
        assert_eq!(ends(moved_shown(&[m("key2", Drive, t0), m("key5", MasterVolume, t0)], stays)), [("key5".to_string(), MasterVolume)]);
    }
}
