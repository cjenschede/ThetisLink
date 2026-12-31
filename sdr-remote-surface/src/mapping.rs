// SPDX-License-Identifier: GPL-2.0-or-later
//! The file of control-surface mappings, next to the client config: which control on which
//! module does which radio function, and the surfaces' own options. One format and one
//! parser for every front end, so the app can read the same file later.
//!
//! One line per entry, fields split on ':':
//!
//! ```text
//! # comment
//! option:ptt_toggle:1
//! option:layered_displays:1
//! option:keep_by_choice:1
//! masterhub:MHFD05AA000000000006:fader2:vfo_a_volume
//! display:MHKB03AA000000000007:knob0:MHKD15AA000000000008:key4
//! in:Menu/RX1:display:MHKB03AA000000000007:knob0:MHKD15AA000000000008:key5
//! layerkey:MHKD15AA000000000008:key11:Menu
//! swapkey:S6:button1:Page1:Page2
//! in:Menu:layerkey:MHKD15AA000000000008:key1:Menu/RX1
//! in:Menu/RX1:masterhub:MHKB03AA000000000007:knob0:vfo_a_tune
//! in:Menu/RX1:keep:MHKD15AA000000000008:key3
//! in:Menu/RX1:empty:MHKD15AA000000000008:key4
//! back:Menu/RX1:MHKD15AA000000000008:key0
//! ready:Menu/RX1
//! group:Volume:MHKD15AA000000000008:key2
//! member:Volume:MHKB03AA000000000007:knob0:MHKD15AA000000000008:key4:vfo_a_volume
//! in:Menu:group:Light:MHKD15AA000000000008:key3
//! member:Light:MHKB03AA000000000007:knob0:MHKD15AA000000000008:key6:ref_level
//! led:MHKB03AA000000000007:knob1:80
//! screen:MHKD15AA000000000008:60
//! ```
//!
//! A `display` line names the screen that shows a turning control's value while it moves:
//! module and control, then the module and screen (`key0`..`key14`, `dial`). A key has its own
//! screen, so a key, a knob press or the dial press has no `display` line. It belongs to a layer
//! like a mapping (`in:<layer>:display:...`, without `in:` the base), and it shows while the
//! control does the function of that layer: in that layer, and in a layer that keeps it from
//! there. A file without `option:layered_displays:1` is from before: its `display` lines were
//! for every layer, and reading it writes the choices that keeps every control as it was.
//!
//! A control does in a layer what it has there (a function, a layer key, a group key), and what
//! it does in the layer above only when that was chosen (`in:<layer>:keep:...`); without that it
//! is empty there, a knob as much as a key. A file without `option:keep_by_choice:1` is from
//! before, when a control without a screen did what it did above unless chosen empty: reading it
//! writes a `keep` for each that did so in a layer of its own panel, so each does what it did.
//!
//! A `led` line sets the brightness of a control's LED, 0 (off) to 100, in steps of 0.1 below 1;
//! `in:<layer>:led:...` for a layer, without a line of its own a layer takes the one above, and
//! without any [`LED_BRIGHTNESS`].
//!
//! A `screen` line sets the brightness (percent) of the screens of a module, in every layer; without
//! one it has the brightness of its make. A `vibration` line is whether a module that vibrates
//! (an N4 Pro) does so, `vibration:<module>:on` or `:off`; without one it is left as it is. A
//! `spot` line is where a module stands in the desktop's drawing of its panel, in quarters of a key
//! from the top left (`spot:<module>:<x>:<y>`); it changes nothing on the panel itself.
//! `option:base_ring:<percent>` is the brightness of the ring of the MasterHub's base, 0 is out;
//! without the line the base does as it does at power on.
//!
//! A `group` line makes a key in a layer the key of a group: its name, then module and key. A
//! group can have a key in more than one layer, one per layer (a line each); its members, and
//! whether it is on, are the same in every layer it has a key. A
//! `member` line puts a turning control in a group: the group's name, the module and control,
//! the module and screen that shows it, and the function it has while the group is on. A
//! group's key switches it on and off; on, its turning controls do its functions and their
//! screens show them; off, they do what they do without it. A group that goes on switches off
//! each other group with one of its turning controls. Which groups are on lives in memory
//! only.
//!
//! A `swapkey` line makes a key in the base switch between two layers of the base, the first
//! and then each press the other (`Page1`, `Page2`, `Page1`, ...); from any other layer it goes
//! to the first. It is no way back: from its pages there is none, unless a back key is chosen.
//! On the pages it stays what it is, like a key on the way. A panel starts on the first page of
//! its first swap key (`start_layer`).
//!
//! Layers form a tree under the base ("home"): `Menu` is a layer of the base, `Menu/RX1` one
//! of `Menu`. A layer key lives in a layer and opens one of its children (`layerkey` lines
//! are the base's, `in:<layer>:layerkey:` lines a layer's). In a layer a control does what is
//! mapped there; else, for a screen control decided `keep`, what it does in the layer above,
//! and nothing when it is `empty` or not decided; a control without a screen does what it does
//! above. The keys that opened the layers on the way stay what they are, so the first one is
//! always there to go home. A layer is `ready` once its keys were chosen.
//!
//! A module is named by its serial number, so a mapping follows the module to any place
//! on the board and survives it being put back.

use crate::masterhub::SCREEN_BRIGHTNESS;
use crate::{ControlKind, RadioFunction, Transmits};

/// The farthest a module's `spot` puts it, each way, in quarters of a key: far past where a row
/// of every module there is ends, so no place is ever held in.
pub const SPOT_MOST: u16 = 4000;

/// The file's name without extension; the front end adds its profile and `.conf`, as
/// for its own config.
pub const FILE_BASE: &str = "thetislink-surfaces";

#[derive(Debug, Clone, PartialEq)]
pub struct Mapping {
    /// The kind of device, e.g. [`crate::masterhub::DEVICE`].
    pub device: String,
    /// The module's serial number.
    pub module: String,
    /// The control on the module, e.g. `fader2`.
    pub control: String,
    pub function: RadioFunction,
    /// The layer this mapping is in; `None` is the base.
    pub layer: Option<String>,
    /// Shown the other way round: lit while its function is off, and then this text in place of
    /// the value (its own `inverse` line, e.g. a press that mutes the sound shows `MUTE`).
    pub inverse: Option<String>,
}

/// A control in a layer (`within`, `None` the base) that opens a child layer (`target`); with
/// `other`, a swap key in the base that switches between `target` and `other`.
#[derive(Debug, Clone, PartialEq)]
pub struct LayerKey {
    pub within: Option<String>,
    pub module: String,
    pub control: String,
    pub target: String,
    pub other: Option<String>,
}

impl LayerKey {
    /// Whether the key opens `layer`: its target, or a swap key's other page.
    pub fn opens(&self, layer: &str) -> bool {
        self.target == layer || self.other.as_deref() == Some(layer)
    }
}

/// The key chosen as the way back out of `layer`, instead of the key that opened it.
#[derive(Debug, Clone, PartialEq)]
pub struct BackKey {
    pub layer: String,
    pub module: String,
    pub control: String,
}

/// What a layer does with a screen control of the layer above: take it over or leave it empty.
#[derive(Debug, Clone, PartialEq)]
pub struct Decision {
    pub layer: String,
    pub module: String,
    pub control: String,
    pub keep: bool,
}

/// Where a control's value is shown while it moves.
#[derive(Debug, Clone, PartialEq)]
pub struct Display {
    /// The layer it belongs to; `None` is the base.
    pub layer: Option<String>,
    pub module: String,
    pub control: String,
    pub screen_module: String,
    pub screen: String,
}

/// A turning control in a group: the screen that shows it while the group is on, and its
/// function then.
#[derive(Debug, Clone, PartialEq)]
pub struct Member {
    pub knob_module: String,
    pub knob: String,
    pub screen_module: String,
    pub screen: String,
    pub function: RadioFunction,
}

/// A key that switches a group: in a layer (`None` the base), on a module's control.
#[derive(Debug, Clone, PartialEq)]
pub struct GroupKey {
    pub layer: Option<String>,
    pub module: String,
    pub control: String,
}

/// A group: its name (one in the file), its keys (at most one per layer, all on one panel), and
/// its turning controls, which are the same in every layer it has a key.
#[derive(Debug, Clone, PartialEq)]
pub struct Group {
    pub name: String,
    pub keys: Vec<GroupKey>,
    pub members: Vec<Member>,
}

impl Group {
    /// Whether a control in `layer` is one of its keys.
    pub fn is_key(&self, module: &str, control: &str, layer: Option<&str>) -> bool {
        self.keys.iter().any(|k| k.module == module && k.control == control && k.layer.as_deref() == layer)
    }

    /// The module of its first key: the panel its keys are on.
    pub fn module(&self) -> &str {
        self.keys.first().map_or("", |k| k.module.as_str())
    }
}

/// A knob of a module that turns through a list of layers, up to the last and back to the first
/// (`carousel` line). Its press switches it on and off, also while it is off; while it is off the
/// knob does what it does in the layer that is on. Whether it is on is kept in the file.
///
/// Two ways of using it (`with_base`): without, the carousel is a mode of its own, switched on to
/// its first layer and off back to the base; with, the base is its place 0 before the first
/// layer, and the press only takes it out of sight, leaving the panel in the layer it is in.
///
/// Where it shows and what switches it: a screen and a key of the panel chosen for it (`display`,
/// `switch`), else its own - the zone of the strip above an N4 Pro's knob, the dial's screen, the
/// press of its knob or of the dial. A roller has no press and a small knob no screen, so theirs
/// are chosen, and may be on another module of the same panel.
#[derive(Debug, Clone, PartialEq)]
pub struct Carousel {
    pub device: String,
    pub module: String,
    pub knob: String,
    pub layers: Vec<String>,
    pub on: bool,
    pub with_base: bool,
    /// The screen chosen to show it on (module, screen).
    pub display: Option<(String, String)>,
    /// The key chosen to switch it (module, control).
    pub switch: Option<(String, String)>,
}

impl Carousel {
    /// The control that switches it on and off (module, control): the key chosen for it, else the
    /// press of its knob or dial; `None` for a roller without a key chosen.
    pub fn switched_by(&self) -> Option<(String, String)> {
        self.switch.clone().or_else(|| press_of_turn(&self.knob).map(|press| (self.module.clone(), press)))
    }

    /// Whether `control` of `module` switches it.
    pub fn switches(&self, module: &str, control: &str) -> bool {
        self.switched_by().is_some_and(|(m, c)| m == module && c == control)
    }

    /// The screen that shows it while it is on (module, screen): the one chosen, else the zone of
    /// the strip above an N4 Pro's knob (`knobN` has `stripN`) or the dial's own; `None` for a
    /// small knob or a roller without one chosen.
    pub fn shown_on(&self) -> Option<(String, String)> {
        if let Some(d) = &self.display {
            return Some(d.clone());
        }
        if self.device == crate::n4pro::DEVICE {
            Some((self.module.clone(), self.knob.replacen("knob", "strip", 1)))
        } else if self.knob == "dial" {
            Some((self.module.clone(), "dial".to_string()))
        } else {
            None
        }
    }

    /// Whether it is on and shows on `screen` of `module`.
    pub fn shows_on(&self, module: &str, screen: &str) -> bool {
        self.on && self.shown_on().is_some_and(|(m, s)| m == module && s == screen)
    }

    /// Whether it takes `control` of `module` as its screen: it is on and the key's screen is the
    /// one chosen for it. Its own screen (a strip's zone, the dial's) is no key's.
    pub fn takes_as_screen(&self, module: &str, control: &str) -> bool {
        self.display.is_some() && screen_of_control(control).is_some_and(|screen| self.shows_on(module, screen))
    }

    /// Whether it turns to the first layer of `layer` or a layer under that one: then that first
    /// layer, and every layer under it, is of its panel, and it is a way out of them. The one
    /// answer for both.
    pub fn reaches(&self, layer: &str) -> bool {
        let top = chain(Some(layer)).first().copied();
        top.is_some() && self.layers.iter().any(|l| chain(Some(l)).first().copied() == top)
    }

    /// Where `active` is in its list: the place of the deepest layer of its chain that is in it,
    /// so a layer under one in the list is at that one. The one answer for what its zone shows
    /// and where a turn goes from.
    pub fn position_of(&self, active: Option<&str>) -> Option<usize> {
        chain(active).iter().rev().find_map(|l| self.layers.iter().position(|x| x == l))
    }

    /// Its places in the order it turns through them: the base first when it has it (`None`),
    /// then its layers.
    pub fn stops(&self) -> Vec<Option<&str>> {
        let base = self.with_base.then_some(None);
        base.into_iter().chain(self.layers.iter().map(|l| Some(l.as_str()))).collect()
    }

    /// The place of `active` among `stops`: its layer's place (`position_of`), or the base's for
    /// the base or a layer it does not reach when it has the base. `None` otherwise.
    pub fn stop_of(&self, active: Option<&str>) -> Option<usize> {
        let shift = usize::from(self.with_base);
        match self.position_of(active) {
            Some(i) => Some(i + shift),
            None if self.with_base => Some(0),
            None => None,
        }
    }
}

/// What follows the layers of a `carousel` line, in this order and each at most once: `base`,
/// `show:<module>:<screen>`, `switch:<module>:<control>`. `None` for anything else.
type CarouselTail = (bool, Option<(String, String)>, Option<(String, String)>);
fn carousel_tail(rest: &[&str]) -> Option<CarouselTail> {
    let mut rest = rest;
    let base = rest.first() == Some(&"base");
    if base {
        rest = &rest[1..];
    }
    let mut take = |word: &str| -> Option<Option<(String, String)>> {
        match rest {
            [w, m, c, more @ ..] if *w == word => {
                rest = more;
                (fits(m) && fits(c)).then(|| Some((m.to_string(), c.to_string())))
            }
            _ => Some(None),
        }
    };
    let display = take("show")?;
    let switch = take("switch")?;
    rest.is_empty().then_some((base, display, switch))
}

/// The press of a knob: `knobN` is pressed as `knobpressN`.
pub fn press_of(knob: &str) -> String {
    knob.replacen("knob", "knobpress", 1)
}

/// The knobs a carousel can be on, by device: those of every kind of module of it
/// (`Module::carousel_knobs`). The file says the device of a carousel, not the kind of its module.
pub fn carousel_knobs(device: &str) -> Vec<&'static str> {
    let mut out: Vec<&'static str> = Vec::new();
    for m in crate::masterhub::Module::ALL.into_iter().filter(|m| m.device() == device) {
        for k in m.carousel_knobs() {
            if !out.contains(k) {
                out.push(k);
            }
        }
    }
    out
}

/// The places of an N4 Pro's swipe list in a layer, and the knobs it runs over. A place is a
/// knob's turn (`knobN`), its press (`knobpressN`) and the zone of the strip above it (`stripN`),
/// with `N` the place: the four knobs are places 0 to 3, and a place past them has lines of its own
/// in the layer. A knob that keeps its own place (`SurfaceConfig::keeps_its_place`) is no place of
/// the list, and the list does not run over it.
#[derive(Debug, Clone, PartialEq)]
pub struct SwipeList {
    /// The places, in order.
    pub places: Vec<usize>,
    /// The knobs the places go over, left to right.
    pub knobs: Vec<usize>,
}

impl SwipeList {
    /// The furthest the list goes: the place on its first knob when its last place is on its last.
    pub fn last_first(&self) -> usize {
        self.places.len().saturating_sub(self.knobs.len())
    }
}

/// The place a control of an N4 Pro is a part of (`knob5`, `knobpress5` and `strip5` of place 5).
pub fn place_number(control: &str) -> Option<usize> {
    place_part(control).map(|(_, n)| n)
}

/// The part of a knob a function goes on at a place of a swipe list: its turn for a function that
/// turns, its zone for a meter, and for a press its zone too, where it shows what it does and its
/// state, unless `on_the_knob` asks for the knob's press; `None` for one that takes none of them.
/// A press on the zone never meets the carousel: a carousel's knob that goes with the list keeps
/// its press for itself (`swiped`), so a press place that lands there would be dead.
pub fn new_place_part(f: RadioFunction, on_the_knob: bool) -> Option<&'static str> {
    if f.accepts(ControlKind::Relative) {
        Some("knob0")
    } else if f.meter().is_some() {
        Some("strip0")
    } else if f.accepts(ControlKind::Button) {
        Some(if on_the_knob { "knobpress0" } else { "strip0" })
    } else {
        None
    }
}

/// The control of place `n` that `f` goes on (`new_place_part`): `strip5` for a press on place 5.
pub fn place_control(f: RadioFunction, on_the_knob: bool, n: usize) -> Option<String> {
    new_place_part(f, on_the_knob).map(|part| format!("{}{n}", part.trim_end_matches('0')))
}

/// A control as the part of a place it is (`SwipeList`): `knob`, `knobpress` or `strip`, and its
/// number.
fn place_part(control: &str) -> Option<(&'static str, usize)> {
    ["knobpress", "knob", "strip"].into_iter().find_map(|part| {
        let n = control.strip_prefix(part)?;
        (!n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())).then(|| n.parse().ok().map(|n| (part, n))).flatten()
    })
}

/// What a control does in a layer.
#[derive(Debug, Clone, PartialEq)]
pub enum Slot {
    Function(RadioFunction),
    /// It opens this layer (or, on the way to the active one, goes back from it).
    LayerKey(String),
    /// It switches between these two layers of the base (a swap key).
    Swap(String, String),
    /// It switches this group on and off.
    Group(String),
    /// It turns its carousel to the next or the layer before.
    CarouselTurn,
    /// It switches its carousel on or off.
    CarouselSwitch,
}

/// The groups that are on, by name. In memory only, like the active layer.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct GroupsOn(Vec<String>);

impl GroupsOn {
    pub fn is_on(&self, name: &str) -> bool {
        self.0.iter().any(|n| n == name)
    }

    /// A press on a group's key: off when it was on; else on, and off each other group that has
    /// one of its turning controls.
    pub fn toggle(&mut self, config: &SurfaceConfig, name: &str) {
        if self.is_on(name) {
            self.0.retain(|n| n != name);
            return;
        }
        let knobs: Vec<(&str, &str)> = config
            .group_named(name)
            .map(|g| g.members.iter().map(|m| (m.knob_module.as_str(), m.knob.as_str())).collect())
            .unwrap_or_default();
        self.0.retain(|n| {
            !config.group_named(n).is_some_and(|g| g.members.iter().any(|m| knobs.contains(&(m.knob_module.as_str(), m.knob.as_str()))))
        });
        self.0.push(name.to_string());
    }

    /// Switches off the groups whose key is on this module (it went away).
    pub fn drop_module(&mut self, config: &SurfaceConfig, module: &str) -> Vec<String> {
        let gone: Vec<String> = self.0.iter().filter(|n| config.group_named(n).is_some_and(|g| g.keys.iter().any(|k| k.module == module))).cloned().collect();
        self.0.retain(|n| !gone.contains(n));
        gone
    }

    /// After a change of the couplings: only groups that still exist stay on, and of groups
    /// that now share a turning control, the one switched on first. Returns those switched off.
    pub fn tidy(&mut self, config: &SurfaceConfig) -> Vec<String> {
        let mut kept: Vec<String> = Vec::new();
        let mut gone: Vec<String> = Vec::new();
        for name in &self.0 {
            let Some(g) = config.group_named(name) else {
                gone.push(name.clone());
                continue;
            };
            let shares = kept.iter().filter_map(|k| config.group_named(k)).any(|k| {
                k.members.iter().any(|a| g.members.iter().any(|b| a.knob_module == b.knob_module && a.knob == b.knob))
            });
            if shares { gone.push(name.clone()) } else { kept.push(name.clone()) }
        }
        self.0 = kept;
        gone
    }

    /// The names that are on.
    pub fn names(&self) -> &[String] {
        &self.0
    }
}

/// What an input from a control does, as the pure decision; the front end carries it out.
#[derive(Debug, Clone, PartialEq)]
pub enum Act {
    Nothing,
    /// In a layer being set up: a press on a screen, to keep it or leave it empty.
    Choose,
    /// Switch to this layer (`None` home).
    Layer(Option<String>),
    /// Switch this group on or off (`GroupsOn::toggle`).
    Group(String),
    /// Run this function with the input.
    Run(RadioFunction),
    /// Turn the carousel of this module by the input (`SurfaceConfig::carousel_next`).
    CarouselTurn,
    /// Switch the carousel of this module on or off (`SurfaceConfig::switch_carousel`).
    CarouselSwitch,
}

/// A layer whose keys were chosen, on the panel of `module`. A layer is a name per panel: the same
/// name can be a layer on two panels, each set up on its own. `None` only from a file of before
/// that, for a layer no key opened; it holds for every panel.
#[derive(Debug, Clone, PartialEq)]
pub struct Ready {
    pub layer: String,
    pub module: Option<String>,
}

/// The kinds of the modules the front-end has had here, by serial: what it knows of a module's
/// panel better than the lines of the file do (a Streonor with only a layer key names no device).
/// Not in the file. Two configs are equal by their lines alone, whatever each was told.
#[derive(Debug, Clone, Default)]
pub struct KnownModules(Vec<(String, crate::masterhub::Module)>);

impl PartialEq for KnownModules {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct SurfaceConfig {
    pub mappings: Vec<Mapping>,
    pub displays: Vec<Display>,
    pub layer_keys: Vec<LayerKey>,
    /// The way back chosen per layer; a layer without one goes back with the key that opened it.
    pub back_keys: Vec<BackKey>,
    pub decisions: Vec<Decision>,
    pub groups: Vec<Group>,
    /// The layers whose keys were chosen, each on its panel.
    pub ready: Vec<Ready>,
    /// The brightness of a control's LED, 0..=100, by module and control.
    pub leds: Vec<Led>,
    /// The brightness of a module's screens, in percent, by module.
    pub screens: Vec<(String, u8)>,
    /// Whether a module vibrates, by module; a module without a line is left as it is.
    pub vibrations: Vec<(String, bool)>,
    /// Where a module stands in the desktop's drawing of its panel, in quarters of a key, by module.
    pub spots: Vec<(String, u16, u16)>,
    /// The brightness of the ring of the MasterHub's base in percent, 0 out; `None` leaves it alone.
    pub base_ring: Option<u8>,
    /// PTT on a surface key latches (press on, press off) instead of hold-to-talk.
    pub ptt_toggle: bool,
    /// The two RF2K-S antennas its antenna toggle key goes between (1 to 4, 5 the external one).
    pub rf2k_antennas: (u8, u8),
    /// The knobs that turn through a list of layers, at most one per module.
    pub carousels: Vec<Carousel>,
    /// What the screen of a receiver's meter shows, per layer (`None` the base), module and control:
    /// the last a press on it went to.
    pub views: Vec<ViewChoice>,
    /// What the front-end told of the modules it had here (`know`).
    pub known: KnownModules,
}

/// What a receiver's meter shows on its screen; a press on that screen goes to the next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum View {
    /// The S reading, as the bar on the main screen.
    SMeter,
    /// The S reading on a curved scale with a needle, as the desktop's analog meter: on a key or
    /// the dial; a strip shows the bar for it (`shown`).
    Analog,
    Spectrum,
    Waterfall,
    /// The spectrum over its waterfall, the line between them where `render::spectrum_height`
    /// puts it (a little lower on the wide strip).
    Both,
}

impl View {
    pub const ALL: [View; 5] = [View::SMeter, View::Analog, View::Spectrum, View::Waterfall, View::Both];

    /// Its word in the file.
    pub fn tag(self) -> &'static str {
        match self {
            View::SMeter => "smeter",
            View::Analog => "analog",
            View::Spectrum => "spectrum",
            View::Waterfall => "waterfall",
            View::Both => "both",
        }
    }

    pub fn of_tag(tag: &str) -> Option<View> {
        View::ALL.into_iter().find(|v| v.tag() == tag)
    }

    /// Whether it shows the receiver's spectrum, which then has to come.
    pub fn wants_spectrum(self) -> bool {
        match self {
            View::SMeter | View::Analog => false,
            View::Spectrum | View::Waterfall | View::Both => true,
        }
    }

    /// What a receiver shows of this on a screen: one without an S reading its spectrum in place of
    /// a meter, one without a `spectrum` (a Yaesu) its bar in place of a spectrum; a screen that is
    /// not `small` (a strip) the bar in place of the curved scale.
    pub fn shown(self, smeter: bool, spectrum: bool, small: bool) -> View {
        match self {
            View::SMeter | View::Analog if !smeter => View::Spectrum,
            View::Spectrum | View::Waterfall | View::Both if !spectrum => View::SMeter,
            View::Analog if !small => View::SMeter,
            View::SMeter | View::Analog | View::Spectrum | View::Waterfall | View::Both => self,
        }
    }

    /// The next on a press: the bar, the curved scale, spectrum, waterfall, both, and round; a view
    /// the screen would show as another (`shown`) is passed.
    pub fn next(self, smeter: bool, spectrum: bool, small: bool) -> View {
        let mut view = self.shown(smeter, spectrum, small);
        // At most five steps: the bar or the spectrum is always shown as itself.
        loop {
            view = match view {
                View::SMeter => View::Analog,
                View::Analog => View::Spectrum,
                View::Spectrum => View::Waterfall,
                View::Waterfall => View::Both,
                View::Both => View::SMeter,
            };
            if view.shown(smeter, spectrum, small) == view {
                return view;
            }
        }
    }

    /// Whether a meter on `control` is drawn on a small screen (a key, the dial), not on a strip.
    pub fn small_screen(control: &str) -> bool {
        !control.starts_with("strip")
    }
}

/// The view a meter's screen shows in a layer (`None` the base).
#[derive(Debug, Clone, PartialEq)]
pub struct ViewChoice {
    pub layer: Option<String>,
    pub module: String,
    pub control: String,
    pub view: View,
}

impl Default for SurfaceConfig {
    fn default() -> Self {
        Self {
            mappings: Vec::new(),
            displays: Vec::new(),
            layer_keys: Vec::new(),
            back_keys: Vec::new(),
            decisions: Vec::new(),
            groups: Vec::new(),
            ready: Vec::new(),
            leds: Vec::new(),
            screens: Vec::new(),
            vibrations: Vec::new(),
            spots: Vec::new(),
            base_ring: None,
            ptt_toggle: false,
            rf2k_antennas: RF2K_ANTENNAS,
            carousels: Vec::new(),
            views: Vec::new(),
            known: KnownModules::default(),
        }
    }
}

/// The antennas of the toggle key until others are chosen; the file only names others.
const RF2K_ANTENNAS: (u8, u8) = (1, 2);

/// An RF2K-S antenna as the file names it: `1` to `4`, `ext`.
fn rf2k_antenna_of(text: &str) -> Option<u8> {
    match text {
        "ext" => Some(5),
        _ => text.parse().ok().filter(|n| (1..=4).contains(n)),
    }
}

fn rf2k_antenna_text(antenna: u8) -> String {
    if antenna == 5 { "ext".to_string() } else { antenna.to_string() }
}

/// What a strip of one picture of before build 99 showed (its `wide` line), as the view of the RX1
/// meter it becomes.
fn old_wide(kind: &str) -> Option<View> {
    match kind {
        "meter" => Some(View::SMeter),
        "spectrum" => Some(View::Spectrum),
        "waterfall" => Some(View::Waterfall),
        _ => None,
    }
}

/// Whether a control can carry a receiver's meter: one with a screen of its own that a press of it
/// reaches (a key, a zone of a strip, the dial's press).
pub fn carries_a_meter(control: &str) -> bool {
    control != "dial" && screen_of_control(control).is_some()
}

/// A name that fits in a field: not empty, no separator, no line break, no space.
fn fits(field: &str) -> bool {
    !field.is_empty() && field.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// A layer: names that each fit, joined by `/`.
fn path_fits(path: &str) -> bool {
    path.split('/').all(fits)
}

/// The first fields of the lines that are not a base mapping; no device is named so.
const RESERVED: &[&str] = &["option", "display", "layerkey", "swapkey", "in", "ready", "group", "member", "led", "screen", "back", "inverse", "carousel", "wide", "view"];

/// The brightness of one LED in a layer (`None` the base), 0..=100; below 1 the LED is dimmed by
/// its colour (`led_output`).
#[derive(Debug, Clone, PartialEq)]
pub struct Led {
    pub layer: Option<String>,
    pub module: String,
    pub control: String,
    pub level: f32,
}

/// What an LED gets at `level`: the module's own brightness (1..=100, 0 off) and the share of its
/// colour. The module goes no lower than 1, so below that the colour is dimmed instead.
pub fn led_output(level: f32) -> (u8, f32) {
    let level = level.clamp(0.0, 100.0);
    if level <= 0.0 {
        (0, 1.0)
    } else if level < 1.0 {
        (1, level)
    } else {
        (level.round() as u8, 1.0)
    }
}

/// A brightness as a line holds it: whole numbers plain, below 1 with one decimal.
fn level_text(level: f32) -> String {
    if level.fract() == 0.0 {
        format!("{level:.0}")
    } else {
        format!("{level:.1}")
    }
}

/// A brightness read from a line: 0..=100, a tenth at most below 1.
fn level_of(text: &str) -> Option<f32> {
    let v: f32 = text.parse().ok()?;
    (v.is_finite() && (0.0..=100.0).contains(&v)).then(|| if v < 1.0 { (v * 10.0).round() / 10.0 } else { v.round() })
}

/// The brightness of an LED without a `led` line (the one measured with the maker's software).
pub const LED_BRIGHTNESS: u8 = 60;

/// Whether a control turns or slides (a knob, a fader, a roller, the dial): only such a control
/// is shown on another screen. Named, so a control of a kind not named here is not one: a key,
/// a knob press and the dial press are presses.
pub fn turns(control: &str) -> bool {
    let numbered = |part: &str| control.strip_prefix(part).is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
    control == "dial" || control == "swipe" || ["knob", "fader", "roller"].into_iter().any(numbered)
}

/// The layer above `layer`; `None` for a layer of the base.
pub fn parent(layer: &str) -> Option<&str> {
    layer.rsplit_once('/').map(|(p, _)| p)
}

/// The layers from the first under the base down to `active`: `A`, `A/B`, `A/B/C`.
pub fn chain(active: Option<&str>) -> Vec<&str> {
    let Some(active) = active else { return Vec::new() };
    active.match_indices('/').map(|(i, _)| &active[..i]).chain(std::iter::once(active)).collect()
}

/// The page a swap key between `first` and `second` shows while `active` is on: `second` while it
/// (or a layer under it) is on, else `first`. The one choice for its screen, its picture and the
/// layer it opens (`layer_key_of`).
pub fn swap_page_shown<'a>(active: Option<&str>, first: &'a str, second: &'a str) -> &'a str {
    if chain(active).contains(&second) {
        second
    } else {
        first
    }
}

/// The layer after a press on a swap key between `first` and `second` while `active` is on:
/// from `first` (or a layer under it) to `second`, from anywhere else to `first`.
pub fn after_swap_key(active: Option<&str>, first: &str, second: &str) -> String {
    match chain(active).first() {
        Some(top) if *top == first => second.to_string(),
        _ => first.to_string(),
    }
}

/// Keeps what `keep` says; whether anything went.
fn retained<T>(list: &mut Vec<T>, keep: impl Fn(&T) -> bool) -> bool {
    let before = list.len();
    list.retain(keep);
    list.len() != before
}

/// Where `layer` is after `old` was renamed to `new`: `new` for `old`, under `new` what was under
/// `old`, else nothing (it did not move). One rule for the file and for a front-end's layer that
/// is on.
pub fn renamed(layer: &str, old: &str, new: &str) -> Option<String> {
    if layer == old {
        Some(new.to_string())
    } else {
        layer.strip_prefix(old).and_then(|rest| rest.strip_prefix('/')).map(|rest| format!("{new}/{rest}"))
    }
}

/// The layer after a press on a key that opens `target`, while `active` is on. A key of a
/// layer on the way to the active one (that layer itself or one above it) switches that layer
/// off, so back to `above`, the layer above it that there is (`above_for`): the active layer's
/// own key goes one up, the first one home. Any other opens its layer.
pub fn after_layer_key(active: Option<&str>, target: &str, above: Option<&str>) -> Option<String> {
    if chain(active).contains(&target) {
        above.map(str::to_string)
    } else {
        Some(target.to_string())
    }
}

/// The turning control of a knob press: `knobpress1` is pressed on `knob1`.
fn knob_of_press(control: &str) -> Option<String> {
    control.strip_prefix("knobpress").map(|n| format!("knob{n}"))
}

/// The press of a knob: `knob1` is pressed as `knobpress1`.
fn press_of_knob(control: &str) -> Option<String> {
    control.strip_prefix("knob").filter(|n| !n.starts_with("press")).map(|n| format!("knobpress{n}"))
}

/// The turn of a press: a knob's (`knob_of_press`), or the dial's.
pub fn turn_of_press(control: &str) -> Option<String> {
    if control == "dialpress" {
        Some("dial".to_string())
    } else {
        knob_of_press(control)
    }
}

/// The press of a turning control: a knob's (`press_of_knob`), or the dial's `dialpress`.
pub fn press_of_turn(control: &str) -> Option<String> {
    if control == "dial" {
        Some("dialpress".to_string())
    } else {
        press_of_knob(control)
    }
}

/// The screen a control belongs to on a module with screens: a keypad key, or the dial (its
/// turn and its press share one).
pub fn screen_of_control(control: &str) -> Option<&str> {
    let numbered = |part: &str| control.strip_prefix(part).is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
    // A key, or a zone of a touch strip: each its own screen.
    if numbered("key") || numbered("strip") {
        Some(control)
    } else if control == "dial" || control == "dialpress" {
        Some("dial")
    } else {
        None
    }
}

/// The controls of a screen, `screen_of_control` the other way round: the dial's turn and its
/// press, any other screen its own control. The one place that knows a screen can have two.
pub fn controls_of_screen(screen: &str) -> Vec<&str> {
    if screen == "dial" {
        vec!["dial", "dialpress"]
    } else {
        vec![screen]
    }
}

/// The control of a screen that carries a receiver's meter (`carries_a_meter`): a key or zone
/// itself, the dial's press.
pub fn meter_control_of_screen(screen: &str) -> Option<&str> {
    controls_of_screen(screen).into_iter().find(|c| carries_a_meter(c))
}

impl SurfaceConfig {
    /// Reads the file's text. Lines it cannot read are returned beside the result, so the
    /// caller can say so in the log instead of dropping them silently. Within one layer a
    /// layer key wins over a function on the same control, wherever its line stands.
    pub fn parse(text: &str) -> (Self, Vec<String>) {
        let mut config = SurfaceConfig::default();
        let mut unread = Vec::new();
        let mut layer_keys: Vec<(Option<String>, String, String, String, String)> = Vec::new();
        let mut swap_keys: Vec<(String, String, String, String, String)> = Vec::new();
        let mut groups: Vec<(Option<String>, String, String, String, String)> = Vec::new();
        let mut members: Vec<String> = Vec::new();
        let mut layered = false;
        let mut by_choice = false;
        let mut old_ready: Vec<String> = Vec::new();
        // Put in once every layer is, so a `ready` is weighed against all of them.
        let mut ready: Vec<Ready> = Vec::new();
        let mut backs: Vec<(String, String, String, String)> = Vec::new();
        let mut inverses: Vec<(Option<String>, String, String, String, String)> = Vec::new();
        // The strip of one picture of before build 99, made an RX1 meter on a zone after the rest is read.
        let mut wides: Vec<(Option<String>, String, View, String)> = Vec::new();
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let parts: Vec<&str> = line.split(':').collect();
            match parts.as_slice() {
                ["option", "ptt_toggle", v] if *v == "0" || *v == "1" => config.ptt_toggle = *v == "1",
                ["option", "layered_displays", "1"] => layered = true,
                ["option", "keep_by_choice", "1"] => by_choice = true,
                // As build 72 wrote it: out.
                ["option", "base_ring_off", "1"] => config.base_ring = Some(0),
                ["option", "base_ring", v] if v.parse::<u8>().is_ok_and(|p| p <= 100) => config.base_ring = v.parse().ok(),
                ["vibration", module, on] if fits(module) && (*on == "on" || *on == "off") => config.set_vibration(module, *on == "on"),
                ["screen", module, percent] if fits(module) => match percent.parse() {
                    Ok(v) if SCREEN_BRIGHTNESS.contains(&v) => config.set_screen_brightness(module, v),
                    _ => unread.push(line.to_string()),
                },
                ["spot", module, x, y] if fits(module) => match (x.parse::<u16>(), y.parse::<u16>()) {
                    (Ok(x), Ok(y)) if x <= SPOT_MOST && y <= SPOT_MOST => config.set_spot(module, x, y),
                    _ => unread.push(line.to_string()),
                },
                ["option", "rf2k_antennas", a, b] => match (rf2k_antenna_of(a), rf2k_antenna_of(b)) {
                    (Some(a), Some(b)) if a != b => config.rf2k_antennas = (a, b),
                    _ => unread.push(line.to_string()),
                },
                ["display", module, control, screen_module, screen]
                    if fits(module) && fits(control) && fits(screen_module) && fits(screen) =>
                {
                    if !config.set_display(None, module, control, screen_module, screen) {
                        unread.push(line.to_string());
                    }
                }
                ["in", layer, "display", module, control, screen_module, screen]
                    if path_fits(layer) && fits(module) && fits(control) && fits(screen_module) && fits(screen) =>
                {
                    if !config.set_display(Some(layer), module, control, screen_module, screen) {
                        unread.push(line.to_string());
                    }
                }
                ["led", module, control, level] if fits(module) && fits(control) => match level_of(level) {
                    Some(v) => config.set_brightness(None, module, control, v),
                    None => unread.push(line.to_string()),
                },
                ["in", layer, "led", module, control, level] if path_fits(layer) && fits(module) && fits(control) => match level_of(level) {
                    Some(v) => config.set_brightness(Some(layer), module, control, v),
                    None => unread.push(line.to_string()),
                },
                ["layerkey", module, control, target] if fits(module) && fits(control) && fits(target) => {
                    layer_keys.push((None, module.to_string(), control.to_string(), target.to_string(), line.to_string()))
                }
                ["carousel", device, module, knob, state, layers, rest @ ..] if (*state == "on" || *state == "off") && fits(device) && fits(module) => {
                    let list: Vec<String> = layers.split(',').map(str::to_string).collect();
                    let made = match carousel_tail(rest) {
                        // Nothing is taken off a control before the whole line holds: the switch
                        // goes last, and only then is the press of the knob cleared, when it is that.
                        Some((base, display, switch)) if config.put_carousel(device, module, knob, &list) => {
                            config.set_carousel_on(module, *state == "on");
                            config.set_carousel_base(module, base);
                            let chosen = config.set_carousel_display(module, display) && config.set_carousel_switch(module, switch);
                            // Half a carousel is none: the one this line made goes again.
                            if !chosen {
                                config.remove_carousel(module);
                            }
                            chosen
                        }
                        _ => false,
                    };
                    if !made {
                        unread.push(line.to_string());
                    }
                }
                ["wide", module, kind] if fits(module) && old_wide(kind).is_some() => {
                    wides.extend(old_wide(kind).map(|v| (None, module.to_string(), v, line.to_string())))
                }
                ["in", layer, "wide", module, kind] if path_fits(layer) && fits(module) && old_wide(kind).is_some() => {
                    wides.extend(old_wide(kind).map(|v| (Some(layer.to_string()), module.to_string(), v, line.to_string())))
                }
                // One view per layer and control, as when chosen with a press: the last line wins.
                ["view", module, control, kind] if fits(module) && fits(control) && View::of_tag(kind).is_some() => {
                    if let Some(view) = View::of_tag(kind) {
                        config.set_view(None, module, control, view);
                    }
                }
                ["in", layer, "view", module, control, kind] if path_fits(layer) && fits(module) && fits(control) && View::of_tag(kind).is_some() => {
                    if let Some(view) = View::of_tag(kind) {
                        config.set_view(Some(layer), module, control, view);
                    }
                }
                ["swapkey", module, control, first, second] if fits(module) && fits(control) && fits(first) && fits(second) => {
                    swap_keys.push((module.to_string(), control.to_string(), first.to_string(), second.to_string(), line.to_string()))
                }
                ["in", layer, "layerkey", module, control, target]
                    if path_fits(layer) && fits(module) && fits(control) && path_fits(target) =>
                {
                    layer_keys.push((Some(layer.to_string()), module.to_string(), control.to_string(), target.to_string(), line.to_string()))
                }
                ["in", layer, choice, module, control]
                    if (*choice == "keep" || *choice == "empty") && path_fits(layer) && fits(module) && fits(control) =>
                {
                    config.decide(layer, module, control, *choice == "keep")
                }
                ["group", name, module, control] if fits(name) && fits(module) && fits(control) => {
                    groups.push((None, name.to_string(), module.to_string(), control.to_string(), line.to_string()))
                }
                ["in", layer, "group", name, module, control] if path_fits(layer) && fits(name) && fits(module) && fits(control) => {
                    groups.push((Some(layer.to_string()), name.to_string(), module.to_string(), control.to_string(), line.to_string()))
                }
                ["member", ..] if parts.len() == 7 => members.push(line.to_string()),
                ["back", layer, module, control] if path_fits(layer) && fits(module) && fits(control) => {
                    backs.push((layer.to_string(), module.to_string(), control.to_string(), line.to_string()))
                }
                ["inverse", module, control, text] if fits(module) && fits(control) && fits(text) => {
                    inverses.push((None, module.to_string(), control.to_string(), text.to_string(), line.to_string()))
                }
                ["in", layer, "inverse", module, control, text] if path_fits(layer) && fits(module) && fits(control) && fits(text) => {
                    inverses.push((Some(layer.to_string()), module.to_string(), control.to_string(), text.to_string(), line.to_string()))
                }
                ["ready", layer] if path_fits(layer) => old_ready.push(layer.to_string()),
                ["ready", layer, module] if path_fits(layer) && fits(module) => {
                    let r = Ready { layer: layer.to_string(), module: Some(module.to_string()) };
                    if !ready.contains(&r) {
                        ready.push(r);
                    }
                }
                ["in", layer, device, module, control, key]
                    if path_fits(layer) && fits(device) && fits(module) && fits(control) && !RESERVED.contains(device) =>
                {
                    // A line refused here (`set_in` says why) is not read, as an unknown one.
                    match RadioFunction::from_config_key(key) {
                        Some(function) if config.set_in(Some(layer), device, module, control, function) => {}
                        _ => unread.push(line.to_string()),
                    }
                }
                [device, module, control, key]
                    if fits(device) && fits(module) && fits(control) && !RESERVED.contains(device) =>
                {
                    // Through `set_in`: a control has one function, also in a file edited by hand, and a
                    // line it refuses is not read, as an unknown one.
                    match RadioFunction::from_config_key(key) {
                        Some(function) if config.set_in(None, device, module, control, function) => {}
                        _ => unread.push(line.to_string()),
                    }
                }
                _ => unread.push(line.to_string()),
            }
        }
        // After the mappings: an inverse belongs to one.
        for (layer, module, control, text, line) in inverses {
            if !config.set_inverse(layer.as_deref(), &module, &control, Some(&text)) {
                unread.push(line);
            }
        }
        // A layer key refused now may be on the key that opened its layer, which is free there once
        // that layer's back key is read: it is tried once more after the ways back.
        let mut layer_keys_again = Vec::new();
        for (within, module, control, target, line) in layer_keys {
            if !config.set_layer_key(within.as_deref(), &module, &control, &target) {
                layer_keys_again.push((within, module, control, target, line));
            }
        }
        for (module, control, first, second, line) in swap_keys {
            if !config.set_swap_key(&module, &control, &first, &second) {
                unread.push(line);
            }
        }
        // The ways back after the layer keys, so a back key is checked against the keys on the way.
        for (layer, module, control, line) in backs {
            if !config.set_back_key(&layer, &module, &control) {
                unread.push(line);
            }
        }
        for (within, module, control, target, line) in layer_keys_again {
            if !config.set_layer_key(within.as_deref(), &module, &control, &target) {
                unread.push(line);
            }
        }
        for (layer, name, module, control, line) in groups {
            if !config.set_group(layer.as_deref(), &name, &module, &control) {
                unread.push(line);
            }
        }
        for line in members {
            let p: Vec<&str> = line.split(':').collect();
            let read = RadioFunction::from_config_key(p[6]).is_some_and(|f| config.add_member(p[1], p[2], p[3], p[4], p[5], f));
            if !read {
                unread.push(line);
            }
        }
        if !layered {
            config.keep_old_displays();
        }
        if !by_choice {
            config.keep_what_was_taken_over();
        }
        for (layer, module, view, line) in wides {
            if !config.wide_to_meter(layer.as_deref(), &module, view) {
                unread.push(line);
            }
        }
        // After every line is in, the strips made meters too: what a layer is on a panel is known.
        config.ready = ready;
        config.ready_per_panel(old_ready);
        config.drop_ready_without_layer();
        (config, unread)
    }

    /// A strip that was one picture (a `wide` line of before build 99) becomes an RX1 meter on the
    /// first zone of the strip that does nothing in that layer (nothing of its own, nothing kept
    /// from above, no group key, no way back), that is no group member's screen, that no layer keeps
    /// from there, and that is not under its carousel, showing what the strip showed. False when there is no such zone.
    fn wide_to_meter(&mut self, layer: Option<&str>, module: &str, view: View) -> bool {
        let device = crate::n4pro::DEVICE;
        let carousel = self.carousel_of(module).and_then(Carousel::shown_on).filter(|(m, _)| m == module).map(|(_, zone)| zone);
        let taken = |c: &SurfaceConfig, zone: &str| {
            c.slot(device, module, zone, layer).is_some()
                || c.is_member_screen(module, zone)
                || c.decisions.iter().any(|d| d.keep && d.module == module && d.control == zone && c.above_for(&d.layer, module) == layer)
        };
        for zone in (0..crate::n4pro::STRIP_ZONES).map(|z| format!("strip{z}")) {
            if Some(&zone) == carousel.as_ref() || taken(self, &zone) {
                continue;
            }
            if self.set_in(layer, device, module, &zone, RadioFunction::Rx1Meter) {
                self.set_view(layer, module, &zone, view);
                return true;
            }
        }
        false
    }

    /// A `ready` line of before layers per panel named only the layer: it holds for each panel
    /// that has that layer, by a module with something in it (`modules_in`: a key or carousel that
    /// opens it, or a line in it), once per panel. A layer that no line names is no layer, and its
    /// line goes.
    fn ready_per_panel(&mut self, old: Vec<String>) {
        for layer in old {
            for module in self.modules_in(&layer) {
                if !self.is_ready(Some(&layer), &|m| self.same_panel(&module, m) != Some(false)) {
                    self.ready.push(Ready { layer: layer.clone(), module: Some(module) });
                }
            }
        }
    }

    /// A `ready` line of a layer that is not there on its module's panel goes: it would make that
    /// layer ready at once when it is made again, before its keys are chosen. After reading, and
    /// by the front-end after every change it saves, so what it has is what a new start would read.
    pub fn drop_ready_without_layer(&mut self) {
        let entries: Vec<(String, String)> = self.layer_entries().into_iter().map(|(l, m)| (l.to_string(), m.to_string())).collect();
        let ready = std::mem::take(&mut self.ready);
        self.ready = ready
            .into_iter()
            .filter(|r| {
                let module = r.module.as_deref().unwrap_or_default();
                entries.iter().any(|(l, m)| *l == r.layer && self.same_panel(module, m) != Some(false))
            })
            .collect();
    }

    /// A file from before `keep_by_choice`: there a control without a screen and without a choice
    /// in a layer did what it did in the layer above. Each that did so, in a layer of its own
    /// panel, gets a `keep` for it there, layers above first (`layers` gives a layer before those
    /// under it), so it does in every layer what it did. A knob's choice holds for its press too.
    /// A layer is of the panels whose modules have something in it (`modules_in`).
    fn keep_what_was_taken_over(&mut self) {
        let mut controls: Vec<(String, String)> = self
            .mappings
            .iter()
            .map(|m| (m.module.clone(), m.control.clone()))
            .chain(self.groups.iter().flat_map(|g| g.keys.iter()).map(|k| (k.module.clone(), k.control.clone())))
            .chain(self.layer_keys.iter().map(|k| (k.module.clone(), k.control.clone())))
            .filter(|(_, c)| screen_of_control(c).is_none())
            .map(|(m, c)| (m, knob_of_press(&c).unwrap_or(c)))
            .collect();
        controls.sort();
        controls.dedup();
        for layer in self.layers() {
            let roots = self.modules_in(&layer);
            for (module, chosen_as) in &controls {
                // A module whose lines do not say its panel counts as of it, as for a back key.
                let of_its_panel = roots.iter().any(|r| self.same_panel(r, module) != Some(false));
                if !of_its_panel || self.decision(&layer, module, chosen_as).is_some() {
                    continue;
                }
                let device = self.mappings.iter().find(|m| &m.module == module).map(|m| m.device.clone()).unwrap_or_default();
                let press = press_of_knob(chosen_as);
                let took_over = [Some(chosen_as.clone()), press].into_iter().flatten().any(|c| {
                    !self.has_own(module, &c, Some(&layer)) && self.slot_in(&device, module, &c, self.above_for(&layer, module)).is_some()
                });
                if took_over {
                    self.decide(&layer, module, chosen_as, true);
                }
            }
        }
    }

    /// A file from before displays had a layer: its `display` lines (now the base's) were for
    /// every layer, and in a layer a control shown on a screen without a choice of its own took
    /// the choice of that screen, or was empty. Now such a control without a choice does what it
    /// does above if it turns, and is empty if it is a screen (the dial); so write the choice it
    /// had where that is not what it does now. Also for a control with a function of its own in
    /// the layer: its choice is still what its knob press goes by.
    /// Only in a layer the control's panel has before any choice is written here: a choice it
    /// writes makes no layer of another panel.
    fn keep_old_displays(&mut self) {
        let old: Vec<Display> = self.displays.clone();
        let owners: Vec<(String, Vec<String>)> = self.layers().into_iter().map(|l| (l.clone(), self.modules_in(&l))).collect();
        for (layer, modules) in owners {
            for d in &old {
                if !modules.iter().any(|m| self.same_panel(&d.module, m) != Some(false)) {
                    continue;
                }
                if self.decisions.iter().any(|x| x.layer == layer && x.module == d.module && x.control == d.control) {
                    continue;
                }
                let on_screen = controls_of_screen(&d.screen);
                let keep = on_screen.iter().any(|c| self.is_opener_on_chain(&d.screen_module, c, Some(&layer)))
                    || self
                        .decisions
                        .iter()
                        .find(|x| x.layer == layer && x.module == d.screen_module && x.control == d.screen)
                        .is_some_and(|x| x.keep);
                // Without a choice a screen control was empty and any other control did what it did
                // above, as `keep_what_was_taken_over` reads it next.
                let now_keeps = screen_of_control(&d.control).is_none();
                if keep != now_keeps {
                    self.decide(&layer, &d.module, &d.control, keep);
                }
            }
        }
    }

    /// The file with each panel's lines together under a heading, the panels in the order of
    /// `panels` (`panel_of` gives a module's panel, `title` a panel's heading); lines of a module
    /// whose panel is not known come last, and the carousels after all of them: a carousel takes
    /// what is on the key it shows on or is switched by, which can be of another panel, so every
    /// function line is read before it. Read back it is the same as `to_text`.
    pub fn to_text_by_panel(&self, panels: &[String], panel_of: &dyn Fn(&str) -> Option<String>, title: &dyn Fn(&str) -> String) -> String {
        let mut out = self.head_text();
        let mut wanted: Vec<Option<String>> = panels.iter().cloned().map(Some).collect();
        for m in self.modules() {
            let p = panel_of(&m);
            if !wanted.contains(&p) {
                wanted.push(p);
            }
        }
        if !wanted.contains(&None) {
            wanted.push(None);
        }
        for panel in wanted {
            let of = |module: &str| panel_of(module) == panel;
            let part = SurfaceConfig {
                mappings: self.mappings.iter().filter(|m| of(&m.module)).cloned().collect(),
                displays: self.displays.iter().filter(|d| of(&d.module)).cloned().collect(),
                layer_keys: self.layer_keys.iter().filter(|k| of(&k.module)).cloned().collect(),
                back_keys: self.back_keys.iter().filter(|b| of(&b.module)).cloned().collect(),
                decisions: self.decisions.iter().filter(|d| of(&d.module)).cloned().collect(),
                groups: self.groups.iter().filter(|g| of(g.module())).cloned().collect(),
                ready: self.ready.iter().filter(|r| r.module.as_deref().map_or(panel.is_none(), |m| of(m))).cloned().collect(),
                leds: self.leds.iter().filter(|x| of(&x.module)).cloned().collect(),
                screens: self.screens.iter().filter(|x| of(&x.0)).cloned().collect(),
                vibrations: self.vibrations.iter().filter(|x| of(&x.0)).cloned().collect(),
                spots: self.spots.iter().filter(|x| of(&x.0)).cloned().collect(),
                carousels: Vec::new(),
                views: self.views.iter().filter(|v| of(&v.module)).cloned().collect(),
                base_ring: self.base_ring,
                ptt_toggle: self.ptt_toggle,
                rf2k_antennas: self.rf2k_antennas,
                known: KnownModules::default(),
            };
            let body = part.body_text();
            if body.is_empty() {
                continue;
            }
            match &panel {
                Some(p) => out.push_str(&format!("\n# {}\n", title(p))),
                None => out.push('\n'),
            }
            out.push_str(&body);
        }
        let carousels = SurfaceConfig { carousels: self.carousels.clone(), ..Default::default() }.body_text();
        if !carousels.is_empty() {
            out.push('\n');
            out.push_str(&carousels);
        }
        out
    }

    /// Every module named in the file.
    pub fn modules(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        let names = self
            .mappings
            .iter()
            .map(|m| &m.module)
            .chain(self.layer_keys.iter().map(|k| &k.module))
            .chain(self.decisions.iter().map(|d| &d.module))
            .chain(self.displays.iter().map(|d| &d.module))
            .chain(self.groups.iter().flat_map(|g| g.keys.iter().map(|k| &k.module)))
            .chain(self.back_keys.iter().map(|b| &b.module))
            .chain(self.leds.iter().map(|x| &x.module))
            .chain(self.screens.iter().map(|x| &x.0))
            .chain(self.vibrations.iter().map(|x| &x.0))
            .chain(self.spots.iter().map(|x| &x.0))
            .chain(self.carousels.iter().flat_map(|c| [Some(&c.module), c.display.as_ref().map(|d| &d.0), c.switch.as_ref().map(|k| &k.0)].into_iter().flatten()))
            .chain(self.views.iter().map(|v| &v.module));
        for n in names {
            if !out.contains(n) {
                out.push(n.clone());
            }
        }
        out
    }

    fn head_text(&self) -> String {
        let mut out = String::from("# ThetisLink control surfaces: device:module serial:control:function\n");
        out.push_str(&format!("option:ptt_toggle:{}\n", self.ptt_toggle as u8));
        out.push_str("option:layered_displays:1\n");
        out.push_str("option:keep_by_choice:1\n");
        if let Some(percent) = self.base_ring {
            out.push_str(&format!("option:base_ring:{percent}\n"));
        }
        if self.rf2k_antennas != RF2K_ANTENNAS {
            let (a, b) = self.rf2k_antennas;
            out.push_str(&format!("option:rf2k_antennas:{}:{}\n", rf2k_antenna_text(a), rf2k_antenna_text(b)));
        }
        out
    }

    pub fn to_text(&self) -> String {
        self.head_text() + &self.body_text()
    }

    fn body_text(&self) -> String {
        let mut out = String::new();
        for m in &self.mappings {
            match &m.layer {
                None => out.push_str(&format!("{}:{}:{}:{}\n", m.device, m.module, m.control, m.function.config_key())),
                Some(layer) => out.push_str(&format!(
                    "in:{layer}:{}:{}:{}:{}\n",
                    m.device,
                    m.module,
                    m.control,
                    m.function.config_key()
                )),
            }
            match (&m.layer, &m.inverse) {
                (None, Some(text)) => out.push_str(&format!("inverse:{}:{}:{text}\n", m.module, m.control)),
                (Some(layer), Some(text)) => out.push_str(&format!("in:{layer}:inverse:{}:{}:{text}\n", m.module, m.control)),
                (_, None) => {}
            }
        }
        for k in &self.layer_keys {
            match (&k.within, &k.other) {
                (None, Some(other)) => out.push_str(&format!("swapkey:{}:{}:{}:{other}\n", k.module, k.control, k.target)),
                (None, None) => out.push_str(&format!("layerkey:{}:{}:{}\n", k.module, k.control, k.target)),
                (Some(layer), _) => out.push_str(&format!("in:{layer}:layerkey:{}:{}:{}\n", k.module, k.control, k.target)),
            }
        }
        for b in &self.back_keys {
            out.push_str(&format!("back:{}:{}:{}\n", b.layer, b.module, b.control));
        }
        for g in &self.groups {
            for k in &g.keys {
                match &k.layer {
                    None => out.push_str(&format!("group:{}:{}:{}\n", g.name, k.module, k.control)),
                    Some(layer) => out.push_str(&format!("in:{layer}:group:{}:{}:{}\n", g.name, k.module, k.control)),
                }
            }
            for m in &g.members {
                out.push_str(&format!(
                    "member:{}:{}:{}:{}:{}:{}\n",
                    g.name,
                    m.knob_module,
                    m.knob,
                    m.screen_module,
                    m.screen,
                    m.function.config_key()
                ));
            }
        }
        for d in &self.decisions {
            let choice = if d.keep { "keep" } else { "empty" };
            out.push_str(&format!("in:{}:{choice}:{}:{}\n", d.layer, d.module, d.control));
        }
        for r in &self.ready {
            match &r.module {
                Some(module) => out.push_str(&format!("ready:{}:{module}\n", r.layer)),
                None => out.push_str(&format!("ready:{}\n", r.layer)),
            }
        }
        for d in &self.displays {
            let line = format!("display:{}:{}:{}:{}", d.module, d.control, d.screen_module, d.screen);
            match &d.layer {
                None => out.push_str(&format!("{line}\n")),
                Some(l) => out.push_str(&format!("in:{l}:{line}\n")),
            }
        }
        for Led { layer, module, control, level } in &self.leds {
            let level = level_text(*level);
            if let Some(layer) = layer {
                out.push_str(&format!("in:{layer}:led:{module}:{control}:{level}\n"));
                continue;
            }
            out.push_str(&format!("led:{module}:{control}:{level}\n"));
        }
        for (module, percent) in &self.screens {
            out.push_str(&format!("screen:{module}:{percent}\n"));
        }
        for (module, on) in &self.vibrations {
            out.push_str(&format!("vibration:{module}:{}\n", if *on { "on" } else { "off" }));
        }
        for (module, x, y) in &self.spots {
            out.push_str(&format!("spot:{module}:{x}:{y}\n"));
        }
        for ViewChoice { layer, module, control, view } in &self.views {
            let view = view.tag();
            match layer {
                None => out.push_str(&format!("view:{module}:{control}:{view}\n")),
                Some(l) => out.push_str(&format!("in:{l}:view:{module}:{control}:{view}\n")),
            }
        }
        for c in &self.carousels {
            let state = if c.on { "on" } else { "off" };
            let base = if c.with_base { ":base" } else { "" };
            let show = c.display.as_ref().map_or(String::new(), |(m, s)| format!(":show:{m}:{s}"));
            let switch = c.switch.as_ref().map_or(String::new(), |(m, k)| format!(":switch:{m}:{k}"));
            out.push_str(&format!("carousel:{}:{}:{}:{state}:{}{base}{show}{switch}\n", c.device, c.module, c.knob, c.layers.join(",")));
        }
        out
    }

    /// Shows a turning control's value on a screen while it moves, in `layer`; one screen per
    /// control and layer. Refused (false) for a press (`turns`): a key has its own screen.
    pub fn set_display(&mut self, layer: Option<&str>, module: &str, control: &str, screen_module: &str, screen: &str) -> bool {
        if !turns(control) {
            return false;
        }
        self.displays.retain(|d| !(d.module == module && d.control == control && d.layer.as_deref() == layer));
        self.displays.push(Display {
            layer: layer.map(str::to_string),
            module: module.to_string(),
            control: control.to_string(),
            screen_module: screen_module.to_string(),
            screen: screen.to_string(),
        });
        true
    }

    /// Sets the brightness of a module's screens, in percent, inside `SCREEN_BRIGHTNESS`.
    pub fn set_screen_brightness(&mut self, module: &str, percent: u8) {
        self.screens.retain(|s| s.0 != module);
        self.screens.push((module.to_string(), percent.clamp(*SCREEN_BRIGHTNESS.start(), *SCREEN_BRIGHTNESS.end())));
    }

    /// The brightness of a module's screens in percent: its `screen` line, `None` without one.
    pub fn screen_brightness(&self, module: &str) -> Option<u8> {
        self.screens.iter().find(|s| s.0 == module).map(|s| s.1)
    }

    /// Sets whether a module vibrates.
    pub fn set_vibration(&mut self, module: &str, on: bool) {
        self.vibrations.retain(|v| v.0 != module);
        self.vibrations.push((module.to_string(), on));
    }

    /// Whether a module vibrates: its `vibration` line, `None` without one.
    pub fn vibration(&self, module: &str) -> Option<bool> {
        self.vibrations.iter().find(|v| v.0 == module).map(|v| v.1)
    }

    /// Puts a module at a place of the drawing of its panel, at most `SPOT_MOST` each way.
    pub fn set_spot(&mut self, module: &str, x: u16, y: u16) {
        self.spots.retain(|s| s.0 != module);
        self.spots.push((module.to_string(), x.min(SPOT_MOST), y.min(SPOT_MOST)));
    }

    /// Where a module stands in the drawing of its panel: its `spot` line, `None` without one.
    pub fn spot(&self, module: &str) -> Option<(u16, u16)> {
        self.spots.iter().find(|s| s.0 == module).map(|s| (s.1, s.2))
    }

    /// Sets the brightness of a control's LED, 0..=100 (higher is taken as 100).
    pub fn set_brightness(&mut self, layer: Option<&str>, module: &str, control: &str, level: f32) {
        self.leds.retain(|l| !(l.module == module && l.control == control && l.layer.as_deref() == layer));
        let level = level_of(&level.to_string()).unwrap_or(if level > 100.0 { 100.0 } else { 0.0 });
        self.leds.push(Led { layer: layer.map(str::to_string), module: module.to_string(), control: control.to_string(), level });
    }

    /// The brightness of a control's LED: its `led` line, else [`LED_BRIGHTNESS`].
    pub fn brightness(&self, module: &str, control: &str, active: Option<&str>) -> f32 {
        let own = |l: Option<&str>| self.leds.iter().find(|x| x.module == module && x.control == control && x.layer.as_deref() == l).map(|x| x.level);
        let mut layer = active;
        loop {
            if let Some(v) = own(layer) {
                return v;
            }
            match layer {
                Some(l) => layer = parent(l),
                None => return LED_BRIGHTNESS as f32,
            }
        }
    }

    /// The screen chosen for this control in `layer` itself.
    pub fn display_in(&self, module: &str, control: &str, layer: Option<&str>) -> Option<&Display> {
        self.displays.iter().find(|d| d.module == module && d.control == control && d.layer.as_deref() == layer)
    }

    /// The screen that shows this control's value while `active` is on: the one of the layer
    /// its function comes from (that layer, or one it is kept from).
    pub fn display_now(&self, module: &str, control: &str, active: Option<&str>) -> Option<&Display> {
        let from = self.function_layer(module, control, active)?;
        self.display_in(module, control, from.as_deref())
    }

    /// The layer a control's function comes from while `active` is on, as `slot_in` finds it;
    /// `None` without a function.
    fn function_layer(&self, module: &str, control: &str, layer: Option<&str>) -> Option<Option<String>> {
        if self.layer_keys.iter().any(|k| k.within.as_deref() == layer && k.module == module && k.control == control) {
            return None;
        }
        if self.mappings.iter().any(|m| m.module == module && m.control == control && m.layer.as_deref() == layer) {
            return Some(layer.map(str::to_string));
        }
        if self.groups.iter().any(|g| g.is_key(module, control, layer)) {
            return None;
        }
        let layer = layer?;
        if self.keeps(layer, module, control) {
            self.function_layer(module, control, self.above_for(layer, module))
        } else {
            None
        }
    }

    /// Removes a mapping, and the screen chosen for it in its layer.
    pub fn remove(&mut self, index: usize) {
        if index < self.mappings.len() {
            let m = self.mappings.remove(index);
            self.displays.retain(|d| !(d.module == m.module && d.control == m.control && d.layer == m.layer));
        }
    }

    /// Removes a layer key.
    pub fn remove_layer_key(&mut self, index: usize) {
        if index < self.layer_keys.len() {
            self.layer_keys.remove(index);
        }
    }

    /// Whether a control is a key that opens `layer`. A layer can have more than one; each
    /// counts, so the way back is there as long as one of them is.
    fn opens(&self, module: &str, control: &str, layer: &str) -> bool {
        self.layer_keys.iter().any(|k| k.other.is_none() && k.target == layer && k.module == module && k.control == control)
    }

    /// Whether a control is a swap key one of whose pages is `layer`.
    fn swaps_to(&self, module: &str, control: &str, layer: &str) -> bool {
        self.layer_keys.iter().any(|k| k.other.is_some() && k.opens(layer) && k.module == module && k.control == control)
    }

    /// Whether a control is the way back out of `layer`: its chosen back key, or without one
    /// a key that opened it.
    fn is_way_back(&self, module: &str, control: &str, layer: &str) -> bool {
        // The back key of this module's panel; a module whose panel the lines do not say counts as
        // of the panel, as one name was one layer before layers per panel.
        match self.back_key(layer, &|m| self.same_panel(m, module) != Some(false)) {
            Some(b) => b.module == module && b.control == control,
            None => self.opens(module, control, layer),
        }
    }

    /// The back key chosen for `layer` on a panel (`of_panel`), if any.
    pub fn back_key(&self, layer: &str, of_panel: &dyn Fn(&str) -> bool) -> Option<&BackKey> {
        self.back_keys.iter().find(|b| b.layer == layer && of_panel(&b.module))
    }

    /// Whether a control is the way back of a layer on the way to `active` (those stay what
    /// they are).
    pub fn is_opener_on_chain(&self, module: &str, control: &str, active: Option<&str>) -> bool {
        chain(active).iter().any(|l| self.is_way_back(module, control, l) || self.swaps_to(module, control, l))
    }

    /// Makes a control the way back out of `layer`; the key that opened it becomes an ordinary
    /// control there. What the control had in that layer goes. Refused (false) on the way back
    /// of a layer above or below (one key, one way back on a chain), on a key that opens a layer
    /// under this one (it would be lost), on a swap key (its other page would be lost), on a
    /// member's screen, on the press of a carousel's knob, on a key chosen to show a carousel, and
    /// for a name that does not fit.
    pub fn set_back_key(&mut self, layer: &str, module: &str, control: &str) -> bool {
        let below = format!("{layer}/");
        let same = |m: &str, c: &str| m == module && c == control;
        if !path_fits(layer)
            || !fits(module)
            || !fits(control)
            || self.is_opener_on_chain(module, control, parent(layer))
            || self.back_keys.iter().any(|b| b.layer.starts_with(&below) && same(&b.module, &b.control))
            || self.layer_keys.iter().any(|k| {
                k.within.as_deref().is_some_and(|w| w == layer || w.starts_with(&below)) && same(&k.module, &k.control)
            })
            || self.layer_keys.iter().any(|k| k.other.is_some() && same(&k.module, &k.control))
            || self.is_member_screen(module, control)
            || self.is_carousel_press(module, control)
            || self.is_carousel_screen(module, control)
        {
            return false;
        }
        self.mappings.retain(|m| !(m.module == module && m.control == control && m.layer.as_deref() == Some(layer)));
        self.drop_group_key(module, control, Some(layer));
        self.layer_keys.retain(|k| !(k.within.as_deref() == Some(layer) && k.module == module && k.control == control));
        let replaced: Vec<BackKey> =
            self.back_keys.iter().filter(|b| b.layer == layer && self.same_panel(&b.module, module) != Some(false)).cloned().collect();
        self.back_keys.retain(|b| !replaced.contains(b));
        self.back_keys.push(BackKey { layer: layer.to_string(), module: module.to_string(), control: control.to_string() });
        true
    }

    /// Tells the kind of a module the front-end has here, so its panel is known also where its
    /// lines do not say it (`panel_by_lines`). Kept while the program runs, not in the file. What
    /// is one panel may change by it, so a `ready` kept at the start for a layer that is not on its
    /// panel goes now (`drop_ready_without_layer`), before a layer of that name can be made there.
    pub fn know(&mut self, serial: &str, module: crate::masterhub::Module) {
        self.known.0.retain(|(s, _)| s != serial);
        self.known.0.push((serial.to_string(), module));
        self.drop_ready_without_layer();
    }

    /// The panel of a module (`masterhub::panel_name`): by its kind when the front-end told it
    /// (`know`), else by the device its lines name, its mapping lines or else its carousel; `None`
    /// when nothing says. The front-end asks the same for a module that is not here.
    pub fn panel_by_lines(&self, module: &str) -> Option<String> {
        if let Some((_, kind)) = self.known.0.iter().find(|(s, _)| s == module) {
            return Some(crate::masterhub::panel_name(*kind, module));
        }
        let device = self
            .mappings
            .iter()
            .find(|m| m.module == module)
            .map(|m| m.device.as_str())
            .or_else(|| self.carousels.iter().find(|c| c.module == module).map(|c| c.device.as_str()))?;
        Some(match crate::masterhub::Module::own_panel_of(device) {
            Some(own) => crate::masterhub::panel_name(own, module),
            None => crate::masterhub::DEVICE.to_string(),
        })
    }

    /// Whether two modules are of one panel by their lines (`panel_by_lines`): the same module
    /// always; a panel that is one module (an N4 Pro, a Streonor) never with another; `None` when
    /// the lines of either do not say otherwise.
    pub fn same_panel(&self, a: &str, b: &str) -> Option<bool> {
        if a == b {
            return Some(true);
        }
        let (pa, pb) = (self.panel_by_lines(a), self.panel_by_lines(b));
        let one_module = |p: &Option<String>| p.as_deref().is_some_and(|p| p != crate::masterhub::DEVICE);
        if one_module(&pa) || one_module(&pb) {
            return Some(false);
        }
        Some(pa? == pb?)
    }

    /// Whether group `name` has a key on another panel than `panel`: a key on `panel` too would
    /// give one group two panels.
    pub fn group_of_other_panel(&self, name: &str, panel: &str, panel_of: &dyn Fn(&str) -> Option<String>) -> bool {
        self.group_named(name).is_some_and(|g| g.keys.iter().any(|k| panel_of(&k.module).is_some_and(|p| p != panel)))
    }

    /// Takes the chosen back key of `layer` on a panel (`of_panel`) away: the key that opened it
    /// there is the way back again, and what was learned on it in that layer (which could never
    /// work again) goes.
    pub fn remove_back_key(&mut self, layer: &str, of_panel: &dyn Fn(&str) -> bool) {
        self.back_keys.retain(|b| !(b.layer == layer && of_panel(&b.module)));
        let openers: Vec<(String, String)> = self
            .layer_keys
            .iter()
            .filter(|k| k.target == layer && of_panel(&k.module))
            .map(|k| (k.module.clone(), k.control.clone()))
            .collect();
        let on_opener = |module: &str, control: &str| openers.iter().any(|(m, c)| m == module && c == control);
        self.mappings.retain(|m| !(m.layer.as_deref() == Some(layer) && on_opener(&m.module, &m.control)));
        for g in &mut self.groups {
            g.keys.retain(|k| !(k.layer.as_deref() == Some(layer) && on_opener(&k.module, &k.control)));
        }
        self.groups.retain(|g| !g.keys.is_empty());
        self.layer_keys.retain(|k| !(k.within.as_deref() == Some(layer) && on_opener(&k.module, &k.control)));
    }

    /// What a control does while `active` is on: the ways back of the layers on the way, else
    /// what the layer gives it (`slot_in`).
    pub fn slot(&self, device: &str, module: &str, control: &str, active: Option<&str>) -> Option<Slot> {
        if self.is_carousel_press(module, control) {
            return Some(Slot::CarouselSwitch);
        }
        if self.carousel_of(module).is_some_and(|c| c.on && control == c.knob) {
            return Some(Slot::CarouselTurn);
        }
        // A screen chosen to show a carousel is that carousel's while it is on: nothing else.
        if self.carousels.iter().any(|c| c.takes_as_screen(module, control)) {
            return None;
        }
        for l in chain(active) {
            if self.is_way_back(module, control, l) {
                return Some(Slot::LayerKey(l.to_string()));
            }
            if let Some(k) = self.layer_keys.iter().find(|k| k.other.is_some() && k.opens(l) && k.module == module && k.control == control) {
                return Some(Slot::Swap(k.target.clone(), k.other.clone().unwrap_or_default()));
            }
        }
        self.slot_in(device, module, control, active)
    }

    /// Whether a control has something of its own in `layer` (a layer key, a function or a
    /// group key there), which wins over what the layer takes from above.
    pub fn has_own(&self, module: &str, control: &str, layer: Option<&str>) -> bool {
        self.layer_keys.iter().any(|k| k.within.as_deref() == layer && k.module == module && k.control == control)
            || self.mappings.iter().any(|m| m.module == module && m.control == control && m.layer.as_deref() == layer)
            || self.groups.iter().any(|g| g.is_key(module, control, layer))
    }

    /// The choice in `layer` for a control (keep what it does above, or empty).
    fn decision(&self, layer: &str, module: &str, control: &str) -> Option<bool> {
        self.decisions.iter().find(|d| d.layer == layer && d.module == module && d.control == control).map(|d| d.keep)
    }

    /// What a control does in `layer` itself: a layer key there, a mapping or a group key there,
    /// else what it does in the layer above when it keeps that (`keeps`), else nothing: a control
    /// assigned above does not appear in a layer unasked, a knob no more than a key.
    pub fn slot_in(&self, device: &str, module: &str, control: &str, layer: Option<&str>) -> Option<Slot> {
        if let Some(k) = self.layer_keys.iter().find(|k| k.within.as_deref() == layer && k.module == module && k.control == control) {
            return Some(match &k.other {
                Some(other) => Slot::Swap(k.target.clone(), other.clone()),
                None => Slot::LayerKey(k.target.clone()),
            });
        }
        if let Some(m) = self
            .mappings
            .iter()
            .find(|m| m.device == device && m.module == module && m.control == control && m.layer.as_deref() == layer)
        {
            return Some(Slot::Function(m.function));
        }
        if let Some(g) = self.groups.iter().find(|g| g.is_key(module, control, layer)) {
            return Some(Slot::Group(g.name.clone()));
        }
        let layer = layer?;
        if self.keeps(layer, module, control) {
            self.slot_in(device, module, control, self.above_for(layer, module))
        } else {
            None
        }
    }

    /// Whether a control takes over in `layer` what it does in the layer above (`above`): only when
    /// that was chosen (a `keep` decision); without one it is empty there, whatever kind of control
    /// it is. A knob press goes with its knob: emptied with it, kept with it. `slot_in` and
    /// `function_layer` both walk up by this.
    fn keeps(&self, layer: &str, module: &str, control: &str) -> bool {
        let knob = knob_of_press(control);
        self.decision(layer, module, knob.as_deref().unwrap_or(control)) == Some(true)
    }

    /// The function of a control while `active` is on.
    pub fn function_of(&self, device: &str, module: &str, control: &str, active: Option<&str>) -> Option<RadioFunction> {
        match self.slot(device, module, control, active) {
            Some(Slot::Function(f)) => Some(f),
            Some(Slot::LayerKey(_)) | Some(Slot::Swap(..)) | Some(Slot::Group(_)) | Some(Slot::CarouselTurn) | Some(Slot::CarouselSwitch) | None => None,
        }
    }

    /// The layer a control opens while `active` is on, if it is a layer key there; of a swap key
    /// the page that is on, else its first.
    pub fn layer_key_of(&self, device: &str, module: &str, control: &str, active: Option<&str>) -> Option<String> {
        match self.slot(device, module, control, active) {
            Some(Slot::LayerKey(t)) => Some(t),
            Some(Slot::Swap(first, second)) => Some(swap_page_shown(active, &first, &second).to_string()),
            Some(Slot::Function(_)) | Some(Slot::Group(_)) | Some(Slot::CarouselTurn) | Some(Slot::CarouselSwitch) | None => None,
        }
    }

    /// A group by its name.
    pub fn group_named(&self, name: &str) -> Option<&Group> {
        self.groups.iter().find(|g| g.name == name)
    }

    /// The groups that work now: on, and one of their keys is a group key in `active` (in its own
    /// layer or kept from above).
    fn groups_now(&self, device: &str, active: Option<&str>, on: &GroupsOn) -> Vec<&Group> {
        self.groups
            .iter()
            .filter(|g| {
                on.is_on(&g.name) && g.keys.iter().any(|k| self.slot(device, &k.module, &k.control, active) == Some(Slot::Group(g.name.clone())))
            })
            .collect()
    }

    /// The member of a group that works now for this turning control.
    pub fn member_now(&self, device: &str, module: &str, control: &str, active: Option<&str>, on: &GroupsOn) -> Option<&Member> {
        self.groups_now(device, active, on).into_iter().flat_map(|g| g.members.iter()).find(|m| m.knob_module == module && m.knob == control)
    }

    /// The member of a group that works now and shows on this screen.
    pub fn member_on_screen(&self, device: &str, module: &str, screen: &str, active: Option<&str>, on: &GroupsOn) -> Option<&Member> {
        self.groups_now(device, active, on).into_iter().flat_map(|g| g.members.iter()).find(|m| m.screen_module == module && m.screen == screen)
    }

    /// The screens in effect while `active` is on, one per control, in the file's order.
    pub fn displays_now(&self, active: Option<&str>) -> Vec<&Display> {
        self.displays.iter().filter(|d| self.display_now(&d.module, &d.control, active) == Some(*d)).collect()
    }

    /// Where each turning control shows now, as (control module, control, screen module,
    /// screen): on its own screen, or while it works in a group only on its member's screen.
    /// A member takes the place of its control's own screen in the list, so the others keep
    /// their places (and their colours) when a group goes on.
    pub fn links(&self, device: &str, active: Option<&str>, on: &GroupsOn) -> Vec<(String, String, String, String)> {
        let member = |m: &Member| (m.knob_module.clone(), m.knob.clone(), m.screen_module.clone(), m.screen.clone());
        let own = self.displays_now(active).into_iter().map(|d| match self.member_now(device, &d.module, &d.control, active, on) {
            Some(m) => member(m),
            None => (d.module.clone(), d.control.clone(), d.screen_module.clone(), d.screen.clone()),
        });
        let members = self.groups_now(device, active, on).into_iter().flat_map(|g| g.members.iter()).filter_map(|m| {
            (self.member_now(device, &m.knob_module, &m.knob, active, on) == Some(m) && self.display_now(&m.knob_module, &m.knob, active).is_none())
                .then(|| member(m))
        });
        own.chain(members).collect()
    }

    /// What a turning control does now: its function in a group that is on, else its own.
    pub fn turn_function(&self, device: &str, module: &str, control: &str, active: Option<&str>, on: &GroupsOn) -> Option<RadioFunction> {
        self.member_now(device, module, control, active, on).map(|m| m.function).or_else(|| self.function_of(device, module, control, active))
    }

    /// What an input does while `active` is on. `setting_up`: the active layer's keys are being
    /// chosen; then only the keys on the way work, a press on a screen to choose chooses
    /// (`candidate`), and nothing else does anything, a PTT key neither. `press` is `Some` for
    /// a press or release, `None` for a turn or a slide. While a group is on, its turning
    /// controls do its functions and a press on its screens does nothing (they show), except on
    /// a group key or layer key; a release does what the key does.
    #[allow(clippy::too_many_arguments)]
    pub fn act(
        &self,
        device: &str,
        module: &str,
        control: &str,
        press: Option<bool>,
        active: Option<&str>,
        setting_up: bool,
        candidate: bool,
        on: &GroupsOn,
    ) -> Act {
        // The carousel goes before a layer being set up: it is the way out of it as well.
        match self.slot(device, module, control, active) {
            Some(Slot::CarouselTurn) if press.is_none() => return Act::CarouselTurn,
            Some(Slot::CarouselSwitch) if press == Some(true) => return Act::CarouselSwitch,
            Some(Slot::CarouselTurn) | Some(Slot::CarouselSwitch) => return Act::Nothing,
            _ => {}
        }
        if setting_up && !self.is_opener_on_chain(module, control, active) {
            return if press == Some(true) && candidate { Act::Choose } else { Act::Nothing };
        }
        match press {
            None => {
                if let Some(m) = self.member_now(device, module, control, active, on) {
                    return Act::Run(m.function);
                }
            }
            // Only the press: a release goes on to what the key is, so a PTT held while its
            // screen joined a group is released.
            Some(true) => {
                let screen = screen_of_control(control).unwrap_or(control);
                let a_key = matches!(self.slot(device, module, control, active), Some(Slot::Group(_)) | Some(Slot::LayerKey(_)) | Some(Slot::Swap(..)));
                if self.member_on_screen(device, module, screen, active, on).is_some() && !a_key {
                    return Act::Nothing;
                }
            }
            Some(false) => {}
        }
        match self.slot(device, module, control, active) {
            Some(Slot::LayerKey(target)) if press == Some(true) => Act::Layer(after_layer_key(active, &target, self.above_for(&target, module))),
            Some(Slot::Swap(first, second)) if press == Some(true) => Act::Layer(Some(after_swap_key(active, &first, &second))),
            Some(Slot::Group(name)) if press == Some(true) => Act::Group(name),
            Some(Slot::LayerKey(_)) | Some(Slot::Swap(..)) | Some(Slot::Group(_)) => Act::Nothing,
            Some(Slot::CarouselTurn) | Some(Slot::CarouselSwitch) => Act::Nothing,
            Some(Slot::Function(f)) => Act::Run(f),
            None => Act::Nothing,
        }
    }

    /// Every entry that belongs to a layer, with that layer and its module: a layer key both in
    /// the layer it is in and in those it opens. One list, so what looks at a panel's layers
    /// misses none.
    fn layer_entries(&self) -> Vec<(&str, &str)> {
        // Every field, without `..`: a new one does not compile until it is looked at here too.
        // A `ready` line says that a layer's keys were chosen; it makes no layer of its own.
        let SurfaceConfig { mappings, displays, layer_keys, back_keys, decisions, groups, ready: _, leds, carousels, views, screens: _, vibrations: _, spots: _, base_ring: _, ptt_toggle: _, rf2k_antennas: _, known: _ } = self;
        let mut out: Vec<(&str, &str)> = Vec::new();
        out.extend(mappings.iter().filter_map(|m| Some((m.layer.as_deref()?, m.module.as_str()))));
        out.extend(displays.iter().filter_map(|d| Some((d.layer.as_deref()?, d.module.as_str()))));
        for k in layer_keys {
            out.extend(k.within.as_deref().map(|w| (w, k.module.as_str())));
            out.extend(std::iter::once(k.target.as_str()).chain(k.other.as_deref()).map(|t| (t, k.module.as_str())));
        }
        out.extend(back_keys.iter().map(|b| (b.layer.as_str(), b.module.as_str())));
        out.extend(decisions.iter().map(|d| (d.layer.as_str(), d.module.as_str())));
        out.extend(groups.iter().flat_map(|g| g.keys.iter()).filter_map(|k| Some((k.layer.as_deref()?, k.module.as_str()))));
        out.extend(leds.iter().filter_map(|x| Some((x.layer.as_deref()?, x.module.as_str()))));
        out.extend(carousels.iter().flat_map(|c| c.layers.iter().map(|l| (l.as_str(), c.module.as_str()))));
        out.extend(views.iter().filter_map(|v| Some((v.layer.as_deref()?, v.module.as_str()))));
        out
    }

    /// The modules with something in `layer`.
    fn modules_in(&self, layer: &str) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for (l, m) in self.layer_entries() {
            if l == layer && !out.iter().any(|o| o == m) {
                out.push(m.to_string());
            }
        }
        out
    }

    /// Whether the panel (`of_panel`) can come into `layer` by itself: from the base or a stop of a
    /// carousel of the panel, a press on one of its keys goes there, step by step, as `act` would
    /// take it in a layer that is set up: a layer or swap key, a way back to the layer above (a back
    /// key, or the key that opened it), a key a layer keeps from the one above. While a layer is
    /// being set up its other keys only choose; that is a step of the user's, so it is not looked at
    /// here, nor are groups on (a layer key does its work then too).
    pub fn reachable(&self, layer: &str, of_panel: &dyn Fn(&str) -> bool) -> bool {
        self.reached(of_panel).iter().any(|l| l.as_deref() == Some(layer))
    }

    /// Every layer the panel (`of_panel`) can come into by itself, the base first (see `reachable`).
    fn reached(&self, of_panel: &dyn Fn(&str) -> bool) -> Vec<Option<String>> {
        // The keys of the panel that can change the layer: those of a layer key, a swap key or a back key.
        let mut keys: Vec<(&str, &str)> = Vec::new();
        for (module, control) in self
            .layer_keys
            .iter()
            .map(|k| (k.module.as_str(), k.control.as_str()))
            .chain(self.back_keys.iter().map(|b| (b.module.as_str(), b.control.as_str())))
        {
            if of_panel(module) && !keys.contains(&(module, control)) {
                keys.push((module, control));
            }
        }
        let mut seen: Vec<Option<String>> = vec![None];
        for c in self.carousels.iter().filter(|c| of_panel(&c.module)) {
            for l in &c.layers {
                if !seen.iter().any(|s| s.as_deref() == Some(l.as_str())) {
                    seen.push(Some(l.clone()));
                }
            }
        }
        let mut i = 0;
        while i < seen.len() {
            let active = seen[i].clone();
            i += 1;
            for &(module, control) in &keys {
                // A module has one device; a function learned on it shadows a key kept from above as in `act`.
                let device = self.mappings.iter().find(|m| m.module == module).map_or("", |m| m.device.as_str());
                let next = match self.slot(device, module, control, active.as_deref()) {
                    Some(Slot::LayerKey(target)) => after_layer_key(active.as_deref(), &target, self.above_for(&target, module)),
                    Some(Slot::Swap(first, second)) => Some(after_swap_key(active.as_deref(), &first, &second)),
                    _ => continue,
                };
                if !seen.contains(&next) {
                    seen.push(next);
                }
            }
        }
        seen
    }

    /// The layers of a panel (`of_panel` says whether a module is of it), in order of name: those
    /// where one of its modules has something. The same name can be a layer of another panel too.
    pub fn layers_of(&self, of_panel: &dyn Fn(&str) -> bool) -> Vec<String> {
        let mut names: Vec<String> = self.layer_entries().into_iter().filter(|(_, m)| of_panel(m)).map(|(l, _)| l.to_string()).collect();
        names.sort();
        names.dedup();
        names
    }

    /// Every layer in the file, of any panel, in order of name.
    pub fn layers(&self) -> Vec<String> {
        self.layers_of(&|_| true)
    }

    /// The layer above `layer` that there is on a panel (`of_panel` says whether a module is of
    /// it, as for `layers_of`), `None` the base: a part of its name that is no layer of that panel
    /// passes on what is above it (a carousel may go to `A/B` without an `A`), also when another
    /// panel has a layer of that name.
    pub fn above_on<'a>(&self, layer: &'a str, of_panel: &dyn Fn(&str) -> bool) -> Option<&'a str> {
        let entries = self.layer_entries();
        let mut up = parent(layer);
        while let Some(l) = up {
            if entries.iter().any(|(n, m)| *n == l && of_panel(m)) {
                return Some(l);
            }
            up = parent(l);
        }
        None
    }

    /// `above_on` for the panel of `module`; a module whose lines do not say its panel counts as
    /// of it, as everywhere.
    pub fn above_for<'a>(&self, layer: &'a str, module: &str) -> Option<&'a str> {
        self.above_on(layer, &|m| self.same_panel(module, m) != Some(false))
    }

    /// Whether a layer's keys were chosen on a panel (`of_panel` says whether a module is of it);
    /// the base always is.
    pub fn is_ready(&self, layer: Option<&str>, of_panel: &dyn Fn(&str) -> bool) -> bool {
        layer.map_or(true, |l| self.ready.iter().any(|r| r.layer == l && r.module.as_deref().map_or(true, of_panel)))
    }

    /// Whether a screen (with its `controls`) is to be chosen while `layer` is set up: none of its
    /// controls opens a layer on the way, and it has something from the layer above that a choice
    /// would change: a control of its own without anything of its own in the layer, or a control
    /// shown on it.
    pub fn to_choose(&self, device: &str, layer: &str, module: &str, screen: &str, controls: &[&str]) -> bool {
        let above = self.above_for(layer, module);
        !controls.iter().any(|c| self.is_opener_on_chain(module, c, Some(layer)))
            && (controls.iter().any(|c| !self.has_own(module, c, Some(layer)) && self.slot(device, module, c, above).is_some())
                || self
                    .displays_now(above)
                    .into_iter()
                    .filter(|d| d.screen_module == module && d.screen == screen)
                    .any(|d| {
                        let press = press_of_knob(&d.control);
                        self.slot(device, &d.module, &d.control, above).is_some()
                            || press.is_some_and(|p| self.slot(device, &d.module, &p, above).is_some())
                    }))
    }

    /// Takes a screen control of the layer above over (`keep`) or leaves it empty, in `layer`.
    pub fn decide(&mut self, layer: &str, module: &str, control: &str, keep: bool) {
        self.decisions.retain(|d| !(d.layer == layer && d.module == module && d.control == control));
        self.decisions.push(Decision { layer: layer.to_string(), module: module.to_string(), control: control.to_string(), keep });
    }

    /// Stores the choice for a screen in `layer`: for its own controls and for every control
    /// shown on it, which go with it.
    pub fn decide_screen(&mut self, layer: &str, module: &str, screen: &str, keep: bool) {
        let own: Vec<String> = controls_of_screen(screen).into_iter().map(str::to_string).collect();
        for c in &own {
            self.decide(layer, module, c, keep);
        }
        let shown: Vec<(String, String)> = self
            .displays_now(self.above_for(layer, module))
            .into_iter()
            .filter(|d| d.screen_module == module && d.screen == screen)
            .map(|d| (d.module.clone(), d.control.clone()))
            .collect();
        for (m, c) in shown {
            self.decide(layer, &m, &c, keep);
        }
    }

    /// Marks a layer's keys chosen on a panel, by a module of that panel with something in it (a
    /// key or carousel that opens it, or a line in it). False when the panel has none.
    pub fn set_ready(&mut self, layer: &str, of_panel: &dyn Fn(&str) -> bool) -> bool {
        if self.is_ready(Some(layer), of_panel) {
            return true;
        }
        let Some(module) = self.modules_in(layer).into_iter().find(|m| of_panel(m)) else { return false };
        self.ready.push(Ready { layer: layer.to_string(), module: Some(module) });
        true
    }

    /// Forgets a layer's choices on a panel, so its keys are chosen again when it is next on there.
    pub fn reset_layer(&mut self, layer: &str, of_panel: &dyn Fn(&str) -> bool) {
        self.decisions.retain(|d| !(d.layer == layer && of_panel(&d.module)));
        self.ready.retain(|r| !(r.layer == layer && r.module.as_deref().map_or(true, of_panel)));
    }

    /// Gives a control a function in the base. A control has one function per layer: an
    /// earlier mapping of the same control in the same layer is replaced.
    pub fn set(&mut self, device: &str, module: &str, control: &str, function: RadioFunction) {
        self.set_in(None, device, module, control, function);
    }

    /// Gives a control a function in a layer (`None`: the base); a layer key of that layer on
    /// the control stops being one. Refused (false) on a key that opens a layer on the way to
    /// `layer`: those stay what they are; on a control a carousel takes now (`is_taken_by_a_carousel`:
    /// its switch, or its chosen screen while it is on); and what keys a transmitter
    /// (`RadioFunction::transmits`, a PTT or the TUNE) on the screen of a member
    /// (`is_member_screen`), which would show the member and not the PTT or TUNE while its group is
    /// on, and whose press would then not switch the TUNE off.
    pub fn set_in(&mut self, layer: Option<&str>, device: &str, module: &str, control: &str, function: RadioFunction) -> bool {
        if self.is_opener_on_chain(module, control, layer)
            || (function.transmits().is_some() && self.is_member_screen(module, control))
            || self.is_taken_by_a_carousel(module, control)
            || (function.meter().is_some() && !carries_a_meter(control))
        {
            return false;
        }
        // A PTT is held while its control is down: not on a control that never says it is up.
        if function.ptt_target().is_some() && crate::n4pro::has_no_release(device, control) {
            return false;
        }
        self.layer_keys.retain(|k| !(k.within.as_deref() == layer && k.module == module && k.control == control));
        self.drop_group_key(module, control, layer);
        // The same function again keeps its inverse; another function starts without one.
        let here = |m: &Mapping| m.device == device && m.module == module && m.control == control && m.layer.as_deref() == layer;
        let inverse = self.mappings.iter().find(|m| here(m) && m.function == function).and_then(|m| m.inverse.clone());
        self.mappings.retain(|m| !here(m));
        self.mappings.push(Mapping {
            device: device.to_string(),
            module: module.to_string(),
            control: control.to_string(),
            function,
            layer: layer.map(str::to_string),
            inverse,
        });
        true
    }

    /// Shows the function of a control in `layer` the other way round, with `text` while its
    /// function is off; `None` takes that away. Refused (false) without a function there, with a
    /// text that does not fit in a field, and on a PTT: its key would be dark while it transmits.
    pub fn set_inverse(&mut self, layer: Option<&str>, module: &str, control: &str, text: Option<&str>) -> bool {
        if text.is_some_and(|t| !fits(t)) {
            return false;
        }
        match self.mappings.iter_mut().find(|m| m.module == module && m.control == control && m.layer.as_deref() == layer) {
            Some(m) if text.is_none() || m.function.ptt_target().is_none() => {
                m.inverse = text.map(str::to_string);
                true
            }
            _ => false,
        }
    }

    /// The inverse text of a control's function while `active` is on: of the mapping its function
    /// comes from (`function_layer`), so a control that keeps what it does above keeps that too.
    pub fn inverse_of(&self, device: &str, module: &str, control: &str, active: Option<&str>) -> Option<&str> {
        self.function_of(device, module, control, active)?;
        let layer = self.function_layer(module, control, active)?;
        self.mappings
            .iter()
            .find(|m| m.device == device && m.module == module && m.control == control && m.layer == layer)
            .and_then(|m| m.inverse.as_deref())
    }

    /// Makes a control in `within` the key that opens `target`, a layer directly under it.
    /// Its function in that layer goes. Refused (false) for a target that is not a child of
    /// `within`, on a key that opens a layer on the way to `within`, on the screen of a member
    /// (`is_member_screen`), on the press of a carousel's knob, and on a key chosen to show a
    /// carousel (`is_carousel_screen`).
    pub fn set_layer_key(&mut self, within: Option<&str>, module: &str, control: &str, target: &str) -> bool {
        let child = path_fits(target) && parent(target) == within;
        if !child
            || self.is_opener_on_chain(module, control, within)
            || self.is_member_screen(module, control)
            || self.is_carousel_press(module, control)
            || self.is_carousel_screen(module, control)
        {
            return false;
        }
        self.mappings.retain(|m| !(m.module == module && m.control == control && m.layer.as_deref() == within));
        self.drop_group_key(module, control, within);
        self.layer_keys.retain(|k| !(k.within.as_deref() == within && k.module == module && k.control == control));
        self.layer_keys.push(LayerKey {
            within: within.map(str::to_string),
            module: module.to_string(),
            control: control.to_string(),
            target: target.to_string(),
            other: None,
        });
        true
    }

    /// Makes a key in the base a swap key between two layers of the base, `first` and `second`
    /// (a press goes to the other one, from elsewhere to `first`). What the key had in the base
    /// goes, and so do a back key on it in any layer and what its pages had on it: on its pages
    /// it is the swap key. Refused (false) for a name that does not fit, a layer that is not of
    /// the base, the same layer twice, a member's screen, the press of a carousel's knob and a key
    /// chosen to show a carousel.
    pub fn set_swap_key(&mut self, module: &str, control: &str, first: &str, second: &str) -> bool {
        let of_base = |l: &str| path_fits(l) && parent(l).is_none();
        if !fits(module)
            || !fits(control)
            || !of_base(first)
            || !of_base(second)
            || first == second
            || self.is_member_screen(module, control)
            || self.is_carousel_press(module, control)
            || self.is_carousel_screen(module, control)
        {
            return false;
        }
        self.mappings.retain(|m| !(m.module == module && m.control == control && m.layer.is_none()));
        self.drop_group_key(module, control, None);
        self.layer_keys.retain(|k| !(k.within.is_none() && k.module == module && k.control == control));
        self.back_keys.retain(|b| !(b.module == module && b.control == control));
        for page in [first, second] {
            self.mappings.retain(|m| !(m.module == module && m.control == control && m.layer.as_deref() == Some(page)));
            self.drop_group_key(module, control, Some(page));
            self.layer_keys.retain(|k| !(k.within.as_deref() == Some(page) && k.module == module && k.control == control));
        }
        self.layer_keys.push(LayerKey {
            within: None,
            module: module.to_string(),
            control: control.to_string(),
            target: first.to_string(),
            other: Some(second.to_string()),
        });
        true
    }

    /// Renames layer `old` of a panel (`of_panel`) to `name` (a name, not a path: it stays under
    /// the same layer), and the layers under it with it; every line of that panel that names them
    /// follows, and a layer of that name on another panel stays as it is. The new path, or `None`
    /// when refused: a name that does not fit, a layer the panel does not have, a name the layer
    /// already has, or one another layer of the panel has.
    pub fn rename_layer(&mut self, old: &str, name: &str, of_panel: &dyn Fn(&str) -> bool) -> Option<String> {
        let layers = self.layers_of(of_panel);
        if !Self::layer_name_fits(name) || !layers.iter().any(|l| l == old) {
            return None;
        }
        let new = match parent(old) {
            Some(above) => format!("{above}/{name}"),
            None => name.to_string(),
        };
        if new == old || layers.iter().any(|l| renamed(l, &new, &new).is_some()) {
            return None;
        }
        let fix = |l: &mut String| {
            if let Some(moved) = renamed(l, old, &new) {
                *l = moved;
            }
        };
        let fix_some = |l: &mut Option<String>| {
            if let Some(l) = l {
                fix(l);
            }
        };
        // Every field, without `..`: a new one does not compile until it is renamed here too.
        let SurfaceConfig { mappings, displays, layer_keys, back_keys, decisions, groups, ready, leds, carousels, views, screens: _, vibrations: _, spots: _, base_ring: _, ptt_toggle: _, rf2k_antennas: _, known: _ } = self;
        mappings.iter_mut().filter(|m| of_panel(&m.module)).for_each(|m| fix_some(&mut m.layer));
        views.iter_mut().filter(|v| of_panel(&v.module)).for_each(|v| fix_some(&mut v.layer));
        carousels.iter_mut().filter(|c| of_panel(&c.module)).flat_map(|c| c.layers.iter_mut()).for_each(fix);
        displays.iter_mut().filter(|d| of_panel(&d.module)).for_each(|d| fix_some(&mut d.layer));
        for k in layer_keys.iter_mut().filter(|k| of_panel(&k.module)) {
            fix_some(&mut k.within);
            fix(&mut k.target);
            fix_some(&mut k.other);
        }
        back_keys.iter_mut().filter(|b| of_panel(&b.module)).for_each(|b| fix(&mut b.layer));
        decisions.iter_mut().filter(|d| of_panel(&d.module)).for_each(|d| fix(&mut d.layer));
        groups.iter_mut().flat_map(|g| g.keys.iter_mut()).filter(|k| of_panel(&k.module)).for_each(|k| fix_some(&mut k.layer));
        ready.iter_mut().filter(|r| r.module.as_deref().map_or(true, of_panel)).for_each(|r| fix(&mut r.layer));
        leds.iter_mut().filter(|x| of_panel(&x.module)).for_each(|x| fix_some(&mut x.layer));
        Some(new)
    }

    /// Removes a layer of a panel (`of_panel`) with everything of that panel in it and under it,
    /// and the keys of that panel that open it; a layer of that name on another panel stays. A swap
    /// key with one page left opens that page as an ordinary layer key. False when there is no such
    /// layer.
    pub fn remove_layer(&mut self, layer: &str, of_panel: &dyn Fn(&str) -> bool) -> bool {
        let gone = |l: &str| renamed(l, layer, layer).is_some();
        let kept = |l: &Option<String>, module: &str| !(l.as_deref().is_some_and(gone) && of_panel(module));
        // Every field, without `..`: a new one does not compile until it is looked at here too.
        let SurfaceConfig { mappings, displays, layer_keys, back_keys, decisions, groups, ready, leds, carousels, views, screens: _, vibrations: _, spots: _, base_ring: _, ptt_toggle: _, rf2k_antennas: _, known: _ } = self;
        let mut went = false;
        went |= retained(views, |v| kept(&v.layer, &v.module));
        for c in carousels.iter_mut().filter(|c| of_panel(&c.module)) {
            went |= retained(&mut c.layers, |l| !gone(l));
        }
        carousels.retain(|c| !c.layers.is_empty());
        went |= retained(mappings, |m| kept(&m.layer, &m.module));
        went |= retained(displays, |d| kept(&d.layer, &d.module));
        for k in layer_keys.iter_mut().filter(|k| of_panel(&k.module)) {
            match k.other.take() {
                Some(other) if gone(&other) => went = true,
                Some(other) if gone(&k.target) => {
                    k.target = other;
                    went = true;
                }
                other => k.other = other,
            }
        }
        went |= retained(layer_keys, |k| kept(&k.within, &k.module) && !(gone(&k.target) && of_panel(&k.module)));
        went |= retained(back_keys, |b| kept(&Some(b.layer.clone()), &b.module));
        went |= retained(decisions, |d| kept(&Some(d.layer.clone()), &d.module));
        for g in groups.iter_mut() {
            went |= retained(&mut g.keys, |k| kept(&k.layer, &k.module));
        }
        groups.retain(|g| !g.keys.is_empty());
        went |= retained(ready, |r| !(gone(&r.layer) && r.module.as_deref().map_or(true, of_panel)));
        went |= retained(leds, |x| kept(&x.layer, &x.module));
        went
    }

    /// What the meter on a control's screen shows in `layer` (`None` the base).
    pub fn set_view(&mut self, layer: Option<&str>, module: &str, control: &str, view: View) {
        self.views.retain(|v| !(v.layer.as_deref() == layer && v.module == module && v.control == control));
        self.views.push(ViewChoice { layer: layer.map(str::to_string), module: module.to_string(), control: control.to_string(), view });
    }

    /// What the meter on a control's screen shows while `active` is on: as chosen in that layer, else
    /// in the nearest layer above it, else `None`.
    pub fn view_of(&self, module: &str, control: &str, active: Option<&str>) -> Option<View> {
        chain(active).into_iter().rev().map(Some).chain(std::iter::once(None)).find_map(|layer| {
            self.views.iter().find(|v| v.layer.as_deref() == layer && v.module == module && v.control == control).map(|v| v.view)
        })
    }

    /// The swipe list of an N4 Pro (`module`) in `layer`, if it has a place past its four knobs.
    pub fn swipe_list(&self, module: &str, layer: Option<&str>) -> Option<SwipeList> {
        let knobs = crate::n4pro::RINGS;
        let last = self
            .mappings
            .iter()
            .filter(|m| m.device == crate::n4pro::DEVICE && m.module == module && m.layer.as_deref() == layer)
            .filter_map(|m| place_part(&m.control))
            .map(|(_, n)| n)
            .filter(|&n| n >= knobs)
            .max()?;
        let free: Vec<usize> = (0..knobs).filter(|&n| !self.keeps_its_place(module, n, layer)).collect();
        if free.is_empty() {
            return None;
        }
        let places = (0..=last).filter(|&n| n >= knobs || free.contains(&n)).collect();
        Some(SwipeList { places, knobs: free })
    }

    /// Whether knob `n` of an N4 Pro keeps its place in `layer`, so that no swipe moves it: a knob
    /// whose turn, press or zone is not a function there (a layer key, the way back, a swap, a group
    /// key), and the carousel's while it is on. So a way into a layer or out of it is never moved by
    /// a swipe, and `reachable` stays true of every place of a list. The carousel's knob while it
    /// is off goes with the list but for its press, which switches it on (`swiped`).
    pub fn keeps_its_place(&self, module: &str, n: usize, layer: Option<&str>) -> bool {
        self.keeps_its_place_with(module, n, layer, self.carousel_of(module).is_some_and(|c| c.on))
    }

    /// `keeps_its_place` with the module's carousel on or off as `on` says: off, its turn, which
    /// is the carousel's while it is on, does not count.
    fn keeps_its_place_with(&self, module: &str, n: usize, layer: Option<&str>, on: bool) -> bool {
        let knob = format!("knob{n}");
        let carousel = self.carousel_of(module).filter(|c| c.knob == knob);
        if carousel.is_some() && on {
            return true;
        }
        // Asked as if off while it is on: its turn is its own. The zone above it is not: with no
        // screen chosen the carousel shows there (`shown_on`), but what else stands on that zone
        // is still there when it is off, so it counts as it would then.
        let as_if_off = |c: &str| carousel.is_some_and(|k| k.on && c == k.knob);
        let press = press_of(&knob);
        [press.clone(), knob.clone(), format!("strip{n}")]
            .iter()
            .filter(|c| carousel.is_none() || **c != press)
            .filter(|c| !as_if_off(c))
            .any(|c| self.slot(crate::n4pro::DEVICE, module, c, layer).is_some_and(|s| !matches!(s, Slot::Function(_))))
    }

    /// The knob of the carousel of an N4 Pro (`module`) when it goes with the swipe list in `layer`
    /// while the carousel is off (`keeps_its_place`), whatever the carousel is now: a place's press
    /// that lands on it is the carousel's, never the place's (`swiped`).
    pub fn carousel_knob_swipes(&self, module: &str, layer: Option<&str>) -> Option<usize> {
        let n: usize = self.carousel_of(module)?.knob.strip_prefix("knob")?.parse().ok()?;
        (n < crate::n4pro::RINGS && !self.keeps_its_place_with(module, n, layer, false)).then_some(n)
    }

    /// Whether a press can go on the knob's press of a place of the swipe list of `module` in
    /// `layer` (`new_place_part`): only while no carousel's knob goes with the list.
    pub fn press_fits_on_the_knob(&self, module: &str, layer: Option<&str>) -> bool {
        self.carousel_knob_swipes(module, layer).is_none()
    }

    /// The places of the swipe list of `module` in `layer` whose press is a function that a
    /// carousel's knob going with the list makes dead where it lands (`carousel_knob_swipes`),
    /// each with whether its zone is free to take it (`press_to_the_strip`).
    pub fn presses_under_the_carousel(&self, module: &str, layer: Option<&str>) -> Vec<(usize, bool)> {
        // The carousel's knob N is place N's own knob (a knob that goes with the list starts at its
        // own place), so its number is a place number here.
        let (Some(its_place), Some(list)) = (self.carousel_knob_swipes(module, layer), self.swipe_list(module, layer)) else { return Vec::new() };
        let device = crate::n4pro::DEVICE;
        list.places
            .iter()
            .copied()
            .filter(|&n| n != its_place && matches!(self.slot(device, module, &format!("knobpress{n}"), layer), Some(Slot::Function(_))))
            .map(|n| (n, self.zone_is_free(module, n, layer)))
            .collect()
    }

    /// Whether the zone of place `n` of an N4 Pro (`module`) in `layer` is free: nothing on it, and
    /// no turn showing its value there (`displays`, as `show_on_its_strip` sets it). A press put on
    /// a zone that shows a knob's value would hide it.
    pub fn zone_is_free(&self, module: &str, n: usize, layer: Option<&str>) -> bool {
        let zone = format!("strip{n}");
        self.slot(crate::n4pro::DEVICE, module, &zone, layer).is_none()
            && !self.displays.iter().any(|d| d.layer.as_deref() == layer && d.screen_module == module && d.screen == zone)
    }

    /// The function on the press of place `n` of the swipe list of `module` in `layer` goes to the
    /// zone of that place, where it shows and a tap does it. Refused (false) without one, with the
    /// zone not free (`zone_is_free`), and where the file refuses it there (`set_in`).
    pub fn press_to_the_strip(&mut self, module: &str, layer: Option<&str>, n: usize) -> bool {
        let device = crate::n4pro::DEVICE;
        let (press, zone) = (format!("knobpress{n}"), format!("strip{n}"));
        let Some(Slot::Function(f)) = self.slot(device, module, &press, layer) else { return false };
        if !self.zone_is_free(module, n, layer) {
            return false;
        }
        let at = self.mappings.iter().position(|m| m.device == device && m.module == module && m.control == press && m.layer.as_deref() == layer);
        let mut after = self.clone();
        if let Some(i) = at {
            after.remove(i);
        }
        if !after.set_in(layer, device, module, &zone, f) {
            return false;
        }
        *self = after;
        true
    }

    /// The control of an N4 Pro (`module`) a knob's part is in `layer` with the list swiped to
    /// `first` (the place on its first knob, held to `SwipeList::last_first`): `knob1` with the
    /// list at its third place is `knob3`. Any other control, and every control of a layer without
    /// a list, as it is. The press of a carousel's knob is the carousel's wherever the list is, and
    /// the press of another knob at that knob's place is nothing (`None`): the carousel switches on
    /// its own knob only.
    pub fn swiped(&self, module: &str, control: &str, layer: Option<&str>, first: usize) -> Option<String> {
        let as_it_is = Some(control.to_string());
        if self.is_carousel_press(module, control) {
            return as_it_is;
        }
        let Some((part, n)) = place_part(control) else { return as_it_is };
        let Some(list) = self.swipe_list(module, layer) else { return as_it_is };
        let Some(at) = list.knobs.iter().position(|&k| k == n) else { return as_it_is };
        let place = format!("{part}{}", list.places[first.min(list.last_first()) + at]);
        (!self.is_carousel_press(module, &place)).then_some(place)
    }

    /// Whether a control of an N4 Pro is a part of a place of a swipe list in `layer`: a place past
    /// the four knobs, or a knob the list goes over. Only a function goes there: a layer key, a way
    /// back or a group key on it would move with a swipe. A knob that keeps its place is none, and
    /// nor is the turn or press of a carousel's knob, which put a layer in the carousel or switch it.
    pub fn is_list_place(&self, module: &str, control: &str, layer: Option<&str>) -> bool {
        let carousel = self.carousel_of(module).is_some_and(|c| c.knob == control) || self.is_carousel_press(module, control);
        place_part(control).is_some_and(|(_, n)| {
            n >= crate::n4pro::RINGS || (!carousel && self.swipe_list(module, layer).is_some_and(|l| l.knobs.contains(&n)))
        })
    }

    /// Whether a swipe list of an N4 Pro (`module`) in `layer` has a knob to go over: one that does
    /// not keep its place.
    pub fn has_a_free_knob(&self, module: &str, layer: Option<&str>) -> bool {
        (0..crate::n4pro::RINGS).any(|n| !self.keeps_its_place(module, n, layer))
    }

    /// The control a new place of the swipe list of an N4 Pro (`module`) in `layer` is learned on,
    /// for a knob's part (`control`): the same part of the first place after every one the layer
    /// names there (a function, a screen it shows on, a view), at least the first past the four
    /// knobs. `None` for a control that is no knob's part, and while no knob is free for the list
    /// to go over (`has_a_free_knob`), for then the place could never be reached.
    pub fn new_place(&self, module: &str, control: &str, layer: Option<&str>) -> Option<String> {
        let (part, _) = place_part(control)?;
        if !self.has_a_free_knob(module, layer) {
            return None;
        }
        let here = |m: &str, l: &Option<String>| m == module && l.as_deref() == layer;
        let named = self
            .mappings
            .iter()
            .filter(|m| m.device == crate::n4pro::DEVICE && here(&m.module, &m.layer))
            .map(|m| m.control.as_str())
            .chain(self.displays.iter().filter(|d| here(&d.module, &d.layer)).map(|d| d.control.as_str()))
            .chain(self.displays.iter().filter(|d| here(&d.screen_module, &d.layer)).map(|d| d.screen.as_str()))
            .chain(self.views.iter().filter(|v| here(&v.module, &v.layer)).map(|v| v.control.as_str()));
        let next = named.filter_map(place_part).map(|(_, n)| n + 1).fold(crate::n4pro::RINGS, usize::max);
        Some(format!("{part}{next}"))
    }

    /// Puts `f` on a new place of the swipe list of an N4 Pro (`module`) in `layer`, on the part of
    /// its knob that takes it (`new_place_part`; a press on the knob's press with `on_the_knob`),
    /// as `put_on_place`: the control it went on, `None` when no new place can be made
    /// (`new_place`) or it does not go there.
    pub fn add_place(&mut self, layer: Option<&str>, module: &str, f: RadioFunction, on_the_knob: bool) -> Option<String> {
        let place = self.new_place(module, new_place_part(f, on_the_knob)?, layer)?;
        self.put_on_place(layer, module, place_number(&place)?, f, on_the_knob)
    }

    /// Puts `f` on place `n` of the swipe list of an N4 Pro (`module`) in `layer`, on the part of
    /// its knob that takes it (`place_control`), its turn shown on the zone of the strip above it
    /// (`show_on_its_strip`): the control it went on. `None` for a function no part takes, a press
    /// on the knob while a carousel's knob goes with the list (`press_fits_on_the_knob`), a knob
    /// that keeps its place (`keeps_its_place`), a zone that is not free (`zone_is_free`), and where
    /// the file refuses it (`set_in`).
    pub fn put_on_place(&mut self, layer: Option<&str>, module: &str, n: usize, f: RadioFunction, on_the_knob: bool) -> Option<String> {
        let control = place_control(f, on_the_knob, n)?;
        let pressed = control.starts_with("knobpress");
        if (pressed && !self.press_fits_on_the_knob(module, layer))
            || (n < crate::n4pro::RINGS && self.keeps_its_place(module, n, layer))
            || (control.starts_with("strip") && !self.zone_is_free(module, n, layer))
        {
            return None;
        }
        if !self.set_in(layer, crate::n4pro::DEVICE, module, &control, f) {
            return None;
        }
        self.show_on_its_strip(layer, module, &control);
        Some(control)
    }

    /// The turn of a new place of a swipe list shows on the zone of the strip above it; a press or
    /// a zone stays as it is.
    pub fn show_on_its_strip(&mut self, layer: Option<&str>, module: &str, control: &str) {
        if turns(control) {
            self.set_display(layer, module, control, module, &control.replacen("knob", "strip", 1));
        }
    }

    /// Whether moving the place at `from` of the swipe list of `module` in `layer` to `to` (as
    /// `move_place` would) brings what keys a transmitter (`RadioFunction::transmits`) onto a
    /// member's screen: the one question `move_place` refuses on, and what the drawing says when
    /// it does. Also asked for a place taken away, which first moves it to the end.
    pub fn place_move_keys_on_a_member(&self, module: &str, layer: Option<&str>, from: usize, to: usize) -> bool {
        let Some(list) = self.swipe_list(module, layer) else { return false };
        if from >= list.places.len() || to >= list.places.len() {
            return false;
        }
        let mut order = list.places.clone();
        let place = order.remove(from);
        order.insert(to, place);
        self.mappings.iter().any(|x| {
            x.module == module
                && x.layer.as_deref() == layer
                && x.function.transmits().is_some()
                && place_part(&x.control).is_some_and(|(part, n)| {
                    order.iter().position(|&o| o == n).is_some_and(|i| self.is_member_screen(module, &format!("{part}{}", list.places[i])))
                })
        })
    }

    /// Puts the place at `from` of the swipe list of an N4 Pro (`module`) in `layer` (an index into
    /// `SwipeList::places`) at `to`, the places between moving up one: all the layer has on that
    /// place goes with it, its turn, press and strip, what shows where, its view and its choices. A
    /// brightness stays: it is of the ring, whatever place is on it (`panel_leds::module_leds`), and
    /// a group's members belong to no layer. Refused (false) without a list,
    /// for an index not in it, for no move, when something other than a function stands on a
    /// place of the list, which `is_list_place` never lets on, and when what keys a transmitter
    /// would land on a member's screen, which `set_in` never lets on.
    pub fn move_place(&mut self, module: &str, layer: Option<&str>, from: usize, to: usize) -> bool {
        let Some(list) = self.swipe_list(module, layer) else { return false };
        if from >= list.places.len() || to >= list.places.len() || from == to {
            return false;
        }
        let mut order = list.places.clone();
        let place = order.remove(from);
        order.insert(to, place);
        // The place that was `order[i]` gets the number `list.places[i]`.
        let number = |control: &str| -> Option<String> {
            let (part, n) = place_part(control)?;
            let i = order.iter().position(|&o| o == n)?;
            Some(format!("{part}{}", list.places[i]))
        };
        if self.list_holds_more_than_functions(module, layer, &list) {
            return false;
        }
        if self.place_move_keys_on_a_member(module, layer, from, to) {
            return false;
        }
        let here = |m: &str, l: Option<&str>| m == module && l == layer;
        // Every field, without `..`: a new one does not compile until it is looked at here too.
        let SurfaceConfig { mappings, displays, layer_keys: _, back_keys: _, decisions, groups: _, ready: _, leds: _, carousels: _, views, screens: _, vibrations: _, spots: _, base_ring: _, ptt_toggle: _, rf2k_antennas: _, known: _ } = self;
        let renumber = |m: &str, l: Option<&str>, c: &mut String| {
            if here(m, l) {
                if let Some(n) = number(c) {
                    *c = n;
                }
            }
        };
        for x in mappings.iter_mut() {
            renumber(&x.module, x.layer.as_deref(), &mut x.control);
        }
        for x in displays.iter_mut() {
            let l = x.layer.clone();
            renumber(&x.module, l.as_deref(), &mut x.control);
            renumber(&x.screen_module, l.as_deref(), &mut x.screen);
        }
        for x in decisions.iter_mut() {
            renumber(&x.module, Some(x.layer.as_str()), &mut x.control);
        }
        for x in views.iter_mut() {
            renumber(&x.module, x.layer.as_deref(), &mut x.control);
        }
        true
    }

    /// Takes the place at `at` of the swipe list of an N4 Pro (`module`) in `layer` (an index into
    /// `SwipeList::places`) away, with all the layer has on it, as `move_place` moves it: it goes
    /// to the end first, so the places after it move up one and no gap is left, and then what is on
    /// the last place goes. A ring's brightness and a group's members stay. Refused (false) as
    /// `move_place` refuses, and for an index not in the list.
    pub fn remove_place(&mut self, module: &str, layer: Option<&str>, at: usize) -> bool {
        let Some(list) = self.swipe_list(module, layer) else { return false };
        let Some(&last) = list.places.last() else { return false };
        if at >= list.places.len() || self.list_holds_more_than_functions(module, layer, &list) {
            return false;
        }
        if at + 1 != list.places.len() && !self.move_place(module, layer, at, list.places.len() - 1) {
            return false;
        }
        let gone = |m: &str, l: Option<&str>, c: &str| m == module && l == layer && place_part(c).is_some_and(|(_, n)| n == last);
        // Every field, without `..`: a new one does not compile until it is looked at here too.
        let SurfaceConfig { mappings, displays, layer_keys: _, back_keys: _, decisions, groups: _, ready: _, leds: _, carousels: _, views, screens: _, vibrations: _, spots: _, base_ring: _, ptt_toggle: _, rf2k_antennas: _, known: _ } = self;
        mappings.retain(|x| !gone(&x.module, x.layer.as_deref(), &x.control));
        displays.retain(|x| !gone(&x.module, x.layer.as_deref(), &x.control) && !gone(&x.screen_module, x.layer.as_deref(), &x.screen));
        decisions.retain(|x| !gone(&x.module, Some(x.layer.as_str()), &x.control));
        views.retain(|x| !gone(&x.module, x.layer.as_deref(), &x.control));
        true
    }

    /// Whether something other than a function stands on a place of `list` in `layer` (a layer
    /// key, a way back, a group key), which `is_list_place` never lets on: then no place of it is
    /// moved or taken away.
    fn list_holds_more_than_functions(&self, module: &str, layer: Option<&str>, list: &SwipeList) -> bool {
        let on_list = |m: &str, l: Option<&str>, c: &str| m == module && l == layer && place_part(c).is_some_and(|(_, n)| list.places.contains(&n));
        self.layer_keys.iter().any(|k| on_list(&k.module, k.within.as_deref(), &k.control))
            || self.back_keys.iter().any(|b| on_list(&b.module, Some(b.layer.as_str()), &b.control))
            || self.groups.iter().flat_map(|g| g.keys.iter()).any(|k| on_list(&k.module, k.layer.as_deref(), &k.control))
    }

    /// Which of the four colours of a swipe list a part of a place of the list of an N4 Pro
    /// (`module`) in `layer` has: its number round the four, so the knobs never show one twice and
    /// what goes out at one end comes in at the other. `None` for a control that is no place of a
    /// list.
    pub fn list_colour(&self, module: &str, control: &str, layer: Option<&str>) -> Option<usize> {
        let (_, n) = place_part(control)?;
        self.swipe_list(module, layer)?.places.contains(&n).then_some(n % crate::n4pro::RINGS)
    }

    /// The carousel of a module, if it has one.
    pub fn carousel_of(&self, module: &str) -> Option<&Carousel> {
        self.carousels.iter().find(|c| c.module == module)
    }

    /// Whether a control is the press of a carousel's knob: it switches the carousel, also while it
    /// is off, so nothing else can be put on it. The knob itself is free for a function, which it
    /// does while its carousel is off.
    pub fn is_carousel_press(&self, module: &str, control: &str) -> bool {
        self.carousel_switched_by(module, control).is_some()
    }

    /// The controls the carousels take from what is on them (module, control): each one's switch,
    /// and while it is on the key chosen to show it. The one answer for what a press there does
    /// (`slot`) and for when a PTT on such a control is let go (a control newly taken). Each control
    /// once, also a key that is both the screen and the switch of one carousel.
    pub fn taken_by_carousels(&self) -> Vec<(String, String)> {
        let mut out: Vec<(String, String)> = Vec::new();
        for c in &self.carousels {
            for taken in c.switched_by().into_iter().chain(c.display.clone().filter(|(m, s)| c.takes_as_screen(m, s))) {
                if !out.contains(&taken) {
                    out.push(taken);
                }
            }
        }
        out
    }

    /// The controls with a function on them in any layer that keys a transmitter until it is let
    /// go or pressed again (module, control, what: `RadioFunction::transmits`).
    pub fn controls_that_key_the_transmitter(&self) -> Vec<(String, String, Transmits)> {
        self.mappings.iter().filter_map(|m| m.function.transmits().map(|t| (m.module.clone(), m.control.clone(), t))).collect()
    }

    /// Whether a carousel takes `control` of `module` now (`taken_by_carousels`): its switch, or
    /// the key chosen to show it while it is on.
    pub fn is_taken_by_a_carousel(&self, module: &str, control: &str) -> bool {
        self.taken_by_carousels().iter().any(|(m, c)| m == module && c == control)
    }

    /// Whether `control` of `module` is the key chosen to show a carousel, on or off: no way to a
    /// layer or a group's goes there, as none is chosen there (`set_carousel_display`).
    pub fn is_carousel_screen(&self, module: &str, control: &str) -> bool {
        self.carousels.iter().any(|c| c.display.as_ref().is_some_and(|(m, s)| m == module && s == control))
    }

    /// The carousel that is on and shows on `screen` of `module`: its strip's zone, the dial, or
    /// the key chosen for it.
    pub fn carousel_shown_on(&self, module: &str, screen: &str) -> Option<&Carousel> {
        self.carousels.iter().find(|c| c.shows_on(module, screen))
    }

    /// The carousel `control` of `module` switches: the press of its knob, or the key chosen for
    /// it on any module (a roller's).
    pub fn carousel_switched_by(&self, module: &str, control: &str) -> Option<&Carousel> {
        self.carousels.iter().find(|c| c.switches(module, control))
    }

    /// Puts a carousel on a knob of a module with `layers` in that order, on (a carousel there
    /// before goes, and so does everything on the knob's press in every layer: a function, a layer,
    /// swap or back key, a group key; one on the knob stays, for while the carousel is off). Refused (false) for a
    /// knob a carousel cannot be on (`carousel_knobs`), and for a list that is empty, has a layer
    /// that does not fit in a line or has one twice.
    pub fn set_carousel(&mut self, device: &str, module: &str, knob: &str, layers: &[String]) -> bool {
        if !self.put_carousel(device, module, knob, layers) {
            return false;
        }
        self.clear_own_press(module);
        true
    }

    /// The carousel of `set_carousel` without taking anything off a control: what is on the press
    /// of its knob stays until that press is known to be its switch (no key chosen for it).
    fn put_carousel(&mut self, device: &str, module: &str, knob: &str, layers: &[String]) -> bool {
        let mut seen: Vec<&String> = Vec::new();
        let list_fits = !layers.is_empty()
            && layers.iter().all(|l| {
                let new = !seen.contains(&l);
                seen.push(l);
                path_fits(l) && new
            });
        if !fits(module) || !carousel_knobs(device).contains(&knob) || !list_fits {
            return false;
        }
        let carousel = Carousel {
            device: device.to_string(),
            module: module.to_string(),
            knob: knob.to_string(),
            layers: layers.to_vec(),
            on: true,
            with_base: false,
            display: None,
            switch: None,
        };
        self.carousels.retain(|c| c.module != module);
        self.carousels.push(carousel);
        true
    }

    /// Takes everything off the press of a module's carousel's knob when that press switches it
    /// (no key chosen for it): from then on it is the carousel's.
    fn clear_own_press(&mut self, module: &str) {
        let own = self.carousel_of(module).filter(|c| c.switch.is_none()).and_then(Carousel::switched_by);
        if let Some((m, press)) = own {
            self.clear_control(&m, &press);
        }
    }

    /// Whether a control is a way to a layer or a group's: a layer, swap or back key, a group key.
    fn is_a_way(&self, module: &str, control: &str) -> bool {
        let on = |m: &str, c: &str| m == module && c == control;
        self.layer_keys.iter().any(|l| on(&l.module, &l.control))
            || self.back_keys.iter().any(|b| on(&b.module, &b.control))
            || self.groups.iter().any(|g| g.keys.iter().any(|gk| on(&gk.module, &gk.control)))
    }

    /// Takes everything off a control in every layer: a function, a layer, swap or back key, a
    /// group key. For a control that becomes a carousel's switch, so a PTT or anything else that
    /// was on it is gone, not hidden.
    fn clear_control(&mut self, module: &str, control: &str) {
        let on = |m: &str, c: &str| m == module && c == control;
        self.mappings.retain(|m| !on(&m.module, &m.control));
        self.layer_keys.retain(|k| !on(&k.module, &k.control));
        self.back_keys.retain(|b| !on(&b.module, &b.control));
        for g in &mut self.groups {
            g.keys.retain(|k| !on(&k.module, &k.control));
        }
        self.groups.retain(|g| !g.keys.is_empty());
    }

    /// The screen a module's carousel shows on (`None` its own: the strip's zone, the dial's
    /// screen), a screen of a key of any module. Refused (false) without a carousel, for a name
    /// that does not fit in a line or is no key's screen, for the screen or switch of another carousel, and
    /// for a key that is a way to a layer or a group's (`is_a_way`), so no layer loses its way
    /// there while the carousel is on.
    pub fn set_carousel_display(&mut self, module: &str, display: Option<(String, String)>) -> bool {
        let fits_one = display.as_ref().is_none_or(|(m, s)| {
            let other = self.carousels.iter().any(|o| o.module != module && (o.display.as_ref() == Some(&(m.clone(), s.clone())) || o.switches(m, s)));
            fits(m) && fits(s) && screen_of_control(s) == Some(s.as_str()) && s.starts_with("key") && !other && !self.is_a_way(m, s)
        });
        match self.carousels.iter_mut().find(|c| c.module == module) {
            Some(c) if fits_one => {
                c.display = display;
                true
            }
            _ => false,
        }
    }

    /// The key that switches a module's carousel (`None` the press of its knob or dial), a key of
    /// any module; the functions on that key go, in every layer (`clear_control`). Refused (false)
    /// without a carousel, for a name that does not fit in a line, for a key another carousel is
    /// switched by or shown on, and for a key that is a way to a layer or a group's (a layer, swap or back
    /// key, a group key), so no layer loses its way there.
    pub fn set_carousel_switch(&mut self, module: &str, switch: Option<(String, String)>) -> bool {
        if self.carousel_of(module).is_none() {
            return false;
        }
        if let Some((m, k)) = &switch {
            let other = self.carousels.iter().any(|o| o.module != module && (o.switches(m, k) || o.display.as_ref() == Some(&(m.clone(), k.clone()))));
            if !fits(m) || !fits(k) || !k.starts_with("key") || other || self.is_a_way(m, k) {
                return false;
            }
            let (m, k) = (m.clone(), k.clone());
            self.clear_control(&m, &k);
        }
        if let Some(c) = self.carousels.iter_mut().find(|c| c.module == module) {
            c.switch = switch;
        }
        // Back to the press of its knob: from now on that press is the switch.
        self.clear_own_press(module);
        true
    }

    /// Puts `layer` last in the carousel on `knob` of a module, or makes that carousel with it as
    /// its first layer (on) when the module has none: a new layer goes straight into the carousel,
    /// without a key of its own. Refused (false) for a layer already in it, for a carousel the
    /// module has on another knob, and where `set_carousel` refuses.
    pub fn add_to_carousel(&mut self, device: &str, module: &str, knob: &str, layer: &str) -> bool {
        match self.carousel_of(module).cloned() {
            Some(c) if c.knob != knob || c.layers.iter().any(|l| l == layer) => false,
            Some(c) => {
                let mut layers = c.layers.clone();
                layers.push(layer.to_string());
                self.change_carousel(&c.device, module, knob, &layers)
            }
            None => self.set_carousel(device, module, knob, &[layer.to_string()]),
        }
    }

    /// The carousel of a module on `knob` with `layers`, keeping whether it is on, whether it has
    /// the base as a stop, and the screen and key chosen for it, when it was there already (a new
    /// one starts on, without the base, on its own screen and press). The one way an existing
    /// carousel is changed, so no choice is lost on the way.
    pub fn change_carousel(&mut self, device: &str, module: &str, knob: &str, layers: &[String]) -> bool {
        let was = self.carousel_of(module).map(|c| (c.on, c.with_base, c.display.clone(), c.switch.clone()));
        if !self.put_carousel(device, module, knob, layers) {
            return false;
        }
        if let Some((on, with_base, display, switch)) = was {
            self.set_carousel_on(module, on);
            self.set_carousel_base(module, with_base);
            // Taken as it was: both were checked when they were chosen.
            if let Some(c) = self.carousels.iter_mut().find(|c| c.module == module) {
                (c.display, c.switch) = (display, switch);
            }
        }
        // The press of its knob, when no key is chosen: also of a knob it was not on before.
        self.clear_own_press(module);
        true
    }

    /// Takes the carousel off a module; whether there was one.
    pub fn remove_carousel(&mut self, module: &str) -> bool {
        retained(&mut self.carousels, |c| c.module != module)
    }

    /// Switches the carousel of a module on or off.
    pub fn set_carousel_on(&mut self, module: &str, on: bool) {
        if let Some(c) = self.carousels.iter_mut().find(|c| c.module == module) {
            c.on = on;
        }
    }

    /// Whether the carousel of a module has the base as its place 0 (`Carousel::with_base`).
    pub fn set_carousel_base(&mut self, module: &str, with_base: bool) {
        if let Some(c) = self.carousels.iter_mut().find(|c| c.module == module) {
            c.with_base = with_base;
        }
    }

    /// Switches the carousel of a module to the other state; whether it is on now (false without one).
    pub fn switch_carousel(&mut self, module: &str) -> bool {
        let on = self.carousel_of(module).is_some_and(|c| !c.on);
        self.set_carousel_on(module, on);
        on
    }

    /// The layer a turn of `steps` on a module's carousel goes to from `active` (`Some(None)` the
    /// base): the next of its stops (or before, for a turn back), up to the last and back to the
    /// first and no further. From a layer under one in the list it goes on from that one; from a
    /// layer it does not reach, from its first stop. `None` without a carousel that is on, without a
    /// turn, and on a stop turned further at its end.
    pub fn carousel_next(&self, module: &str, active: Option<&str>, steps: i8) -> Option<Option<String>> {
        let c = self.carousel_of(module).filter(|c| c.on && steps != 0)?;
        let stops = c.stops();
        let last = stops.len() as i64 - 1;
        let at = c.stop_of(active);
        let from = at.map_or(0, |i| i as i64);
        let next = if at.is_some() { (from + i64::from(steps)).clamp(0, last) } else { 0 };
        let target = stops[next as usize];
        if target == active {
            return None;
        }
        Some(target.map(str::to_string))
    }

    /// The layer a panel starts on: the first page of the first swap key of a module of it
    /// (`of_panel`), else the base.
    pub fn start_layer(&self, of_panel: &dyn Fn(&str) -> bool) -> Option<String> {
        self.layer_keys.iter().find(|k| k.other.is_some() && k.within.is_none() && of_panel(&k.module)).map(|k| k.target.clone())
    }

    /// Makes a key in `layer` the key of group `name`: a new group, or a key of an existing one in
    /// that layer (its key there before goes; its keys in other layers stay). The function, layer
    /// key or other group's key of that control in that layer goes. Refused (false) for a name or
    /// key that does not fit in a line, on a key that opens a layer on the way to `layer`, on the
    /// screen of a member (`is_member_screen`), on the press of a carousel's knob, and on a key
    /// chosen to show a carousel.
    pub fn set_group(&mut self, layer: Option<&str>, name: &str, module: &str, control: &str) -> bool {
        if ![name, module, control].iter().all(|f| fits(f))
            || self.is_opener_on_chain(module, control, layer)
            || self.is_member_screen(module, control)
            || self.is_carousel_press(module, control)
            || self.is_carousel_screen(module, control)
        {
            return false;
        }
        self.mappings.retain(|m| !(m.module == module && m.control == control && m.layer.as_deref() == layer));
        self.layer_keys.retain(|k| !(k.within.as_deref() == layer && k.module == module && k.control == control));
        for g in self.groups.iter_mut().filter(|g| g.name != name) {
            g.keys.retain(|k| !(k.layer.as_deref() == layer && k.module == module && k.control == control));
        }
        self.groups.retain(|g| !g.keys.is_empty());
        let key = GroupKey { layer: layer.map(str::to_string), module: module.to_string(), control: control.to_string() };
        match self.groups.iter_mut().find(|g| g.name == name) {
            Some(g) => {
                g.keys.retain(|k| k.layer.as_deref() != layer);
                g.keys.push(key);
            }
            None => self.groups.push(Group { name: name.to_string(), keys: vec![key], members: Vec::new() }),
        }
        true
    }

    /// A control in `layer` is no longer a group key: that key goes, and a group without keys
    /// goes with its members.
    fn drop_group_key(&mut self, module: &str, control: &str, layer: Option<&str>) {
        for g in &mut self.groups {
            g.keys.retain(|k| !(k.layer.as_deref() == layer && k.module == module && k.control == control));
        }
        self.groups.retain(|g| !g.keys.is_empty());
    }

    /// Puts a turning control in group `name`, shown on a screen, with the function it has while
    /// the group is on; a member with the same turning control or the same screen is replaced.
    /// Refused (false) without that group, for a function a turning control does not take (a PTT
    /// never comes on a knob so), for a name that does not fit in a line, and on a screen that is
    /// a group key, a layer key or what keys a transmitter anywhere (`RadioFunction::transmits`, a
    /// PTT or the TUNE): a press there would be swallowed while the group is on, and the way to
    /// switch it off, to go back, to transmit or to stop the TUNE would be gone from sight. And on
    /// what is no screen (`screen_of_control`: a knob's press, the dial's press), so every question
    /// about a member's screen (`is_member_screen`, `member_on_screen`) is about a screen.
    pub fn add_member(&mut self, name: &str, knob_module: &str, knob: &str, screen_module: &str, screen: &str, function: RadioFunction) -> bool {
        let on_screen = controls_of_screen(screen);
        let a_key = |m: &str, c: &str| {
            m == screen_module
                && on_screen.contains(&c)
        };
        if !function.accepts(ControlKind::Relative)
            || screen_of_control(screen) != Some(screen)
            || ![knob_module, knob, screen_module, screen].iter().all(|f| fits(f))
            || self.groups.iter().any(|g| g.keys.iter().any(|k| a_key(&k.module, &k.control)))
            || self.layer_keys.iter().any(|k| a_key(&k.module, &k.control))
            || self.mappings.iter().any(|m| a_key(&m.module, &m.control) && m.function.transmits().is_some())
        {
            return false;
        }
        let Some(g) = self.groups.iter_mut().find(|g| g.name == name) else { return false };
        // One learned again keeps its place: what shows first on a screen stays first.
        let same = |m: &Member| (m.knob_module == knob_module && m.knob == knob) || (m.screen_module == screen_module && m.screen == screen);
        let at = g.members.iter().position(same).unwrap_or(g.members.len());
        g.members.retain(|m| !same(m));
        g.members.insert(
            at.min(g.members.len()),
            Member {
                knob_module: knob_module.to_string(),
                knob: knob.to_string(),
                screen_module: screen_module.to_string(),
                screen: screen.to_string(),
                function,
            },
        );
        true
    }

    /// Whether a screen keeps what it shows while a control shown there moves: a group key, a
    /// layer key or what keys a transmitter (`RadioFunction::transmits`, a PTT or the TUNE) in
    /// `active` stays in sight (on the dial its press counts too). A receiver's
    /// meter does only where it is drawn, which the panel knows (`panel_spectrum::meter_shown_on`).
    pub fn stays_in_sight(&self, device: &str, module: &str, screen: &str, active: Option<&str>) -> bool {
        controls_of_screen(screen).into_iter().any(|c| match self.slot(device, module, c, active) {
            Some(Slot::Group(_)) | Some(Slot::LayerKey(_)) | Some(Slot::Swap(..)) => true,
            Some(Slot::Function(f)) => f.transmits().is_some(),
            // A knob and its press, never a screen.
            Some(Slot::CarouselTurn) | Some(Slot::CarouselSwitch) | None => false,
        })
    }

    /// Whether a control is (on) the screen of a member of any group: no group key or layer key
    /// goes there, as the group would swallow its press. On the dial its press counts too.
    pub fn is_member_screen(&self, module: &str, control: &str) -> bool {
        let Some(screen) = screen_of_control(control) else { return false };
        self.groups.iter().flat_map(|g| g.members.iter()).any(|m| m.screen_module == module && m.screen == screen)
    }

    /// Removes a group's key in `layer`; the group goes with its last key.
    pub fn remove_group_key(&mut self, group: usize, layer: Option<&str>) {
        if let Some(g) = self.groups.get_mut(group) {
            g.keys.retain(|k| k.layer.as_deref() != layer);
            if g.keys.is_empty() {
                self.groups.remove(group);
            }
        }
    }

    /// Removes a whole group: its keys in every layer and its members.
    pub fn remove_group(&mut self, group: usize) {
        if group < self.groups.len() {
            self.groups.remove(group);
        }
    }

    /// Removes a member from a group.
    pub fn remove_member(&mut self, group: usize, member: usize) {
        if let Some(g) = self.groups.get_mut(group) {
            if member < g.members.len() {
                g.members.remove(member);
            }
        }
    }

    /// Whether a name can be a layer: letters, digits, `_` and `-`, as a field in a line.
    pub fn layer_name_fits(name: &str) -> bool {
        fits(name)
    }

    /// Whether a mapping can be stored: the device, module and control fit in a line.
    pub fn storable(device: &str, module: &str, control: &str) -> bool {
        fits(device) && fits(module) && fits(control)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every module as of one panel, for a file with one.
    fn all(_: &str) -> bool {
        true
    }

    /// A screen's controls lead back to it and every control of a screen is among them; the
    /// meter of the dial is on its press.
    #[test]
    fn a_screen_s_controls_lead_back_to_it() {
        for screen in ["key0", "key14", "strip3", "dial"] {
            for c in controls_of_screen(screen) {
                assert_eq!(screen_of_control(c), Some(screen), "{c}");
            }
        }
        for c in ["key3", "strip1", "dial", "dialpress"] {
            assert!(controls_of_screen(screen_of_control(c).unwrap()).contains(&c), "{c}");
        }
        assert_eq!(controls_of_screen("dial"), ["dial", "dialpress"]);
        assert_eq!(meter_control_of_screen("dial"), Some("dialpress"));
        assert_eq!(meter_control_of_screen("key4"), Some("key4"));
        assert_eq!(meter_control_of_screen("knob0"), None);
    }

    /// Every kind of line of a layer and of one under it goes with it, and nothing else; a swap key
    /// keeps its other page.
    #[test]
    fn a_layer_is_removed_whole() {
        let lines = |l: &str| {
            format!(
                "in:{l}:masterhub:K:key0:ptt\nin:{l}:display:K:knob0:K:key3\nin:{l}:empty:K:key5\nin:{l}:led:K:knob0:40\nin:{l}:group:K:key6:g{}\nready:{l}\nback:{l}:K:key1{}\n",
                l.replace('/', ""),
                l.len()
            )
        };
        let keep = format!("layerkey:K:key1:ab\nlayerkey:K:key8:m\n{}{}", lines("ab"), lines("m"));
        let text = format!("{keep}layerkey:K:key2:a\nin:a:layerkey:K:key4:a/x\nin:m:layerkey:K:key9:m/y\n{}{}{}", lines("a"), lines("a/x"), lines("m/y"));
        let parse = |t: &str| {
            let (c, unread) = SurfaceConfig::parse(t);
            assert!(unread.is_empty(), "{unread:?}");
            c
        };
        let mut c = parse(&text);
        assert!(c.remove_layer("a", &all) && c.remove_layer("m/y", &all));
        assert_eq!(c, parse(&keep));
        assert!(!c.remove_layer("a", &all) && !c.remove_layer("none", &all), "not there");
        assert_eq!(c, parse(&keep));
        for (gone, left) in [("p", "q"), ("q", "p")] {
            let mut c = parse("swapkey:K:key0:p:q\nin:p:masterhub:K:key1:ptt\nin:q:masterhub:K:key1:ptt\n");
            assert!(c.remove_layer(gone, &all));
            assert_eq!(c, parse(&format!("layerkey:K:key0:{left}\nin:{left}:masterhub:K:key1:ptt\n")));
        }
    }

    /// A press shown the other way round: read and written with its mapping, in the base and in a
    /// layer, kept by a layer that keeps the control, kept when the same function is set again
    /// and gone with another; a line without a mapping or with a text that does not fit is not
    /// read. Renaming the layer takes it along, and the file by panel writes it too.
    #[test]
    fn an_inverse_goes_with_its_mapping() {
        let text = "masterhub:K1:knobpress0:rx1_audio\ninverse:K1:knobpress0:MUTE\n\
                    masterhub:K1:knobpress1:nr_toggle\n\
                    in:A:masterhub:K1:knobpress1:nr_toggle\nin:A:inverse:K1:knobpress1:NR_UIT\n\
                    inverse:K1:knobpress2:MUTE\ninverse:K1:knobpress0:NO SPACE\n";
        let (mut c, unread) = SurfaceConfig::parse(text);
        assert_eq!(unread, vec!["inverse:K1:knobpress0:NO SPACE".to_string(), "inverse:K1:knobpress2:MUTE".to_string()]);
        assert_eq!(c.inverse_of("masterhub", "K1", "knobpress0", None), Some("MUTE"));
        assert_eq!(c.inverse_of("masterhub", "K1", "knobpress1", Some("A")), Some("NR_UIT"));
        assert_eq!(c.inverse_of("masterhub", "K1", "knobpress1", None), None, "only in its layer, not the base's");
        // A knob press goes with its knob: kept in the layer, it keeps its inverse.
        c.decide("A", "K1", "knob0", true);
        assert_eq!(c.inverse_of("masterhub", "K1", "knobpress0", Some("A")), Some("MUTE"), "kept from the base");
        c.decide("A", "K1", "knob0", false);
        assert_eq!(c.inverse_of("masterhub", "K1", "knobpress0", Some("A")), None, "emptied in the layer");
        // Written and read back the same, twice.
        let mut once = c.to_text();
        for _ in 0..2 {
            let (again, unread) = SurfaceConfig::parse(&once);
            assert!(unread.is_empty(), "{unread:?}");
            assert_eq!(again.to_text(), once);
            once = again.to_text();
        }
        assert!(once.contains("inverse:K1:knobpress0:MUTE\n") && once.contains("in:A:inverse:K1:knobpress1:NR_UIT\n"), "{once}");
        let by_panel = c.to_text_by_panel(&["P".to_string()], &|_| Some("P".to_string()), &|p| p.to_string());
        assert!(by_panel.contains("inverse:K1:knobpress0:MUTE\n"), "{by_panel}");
        // The same function again keeps it; another does not.
        c.set("masterhub", "K1", "knobpress0", RadioFunction::Rx1Audio);
        assert_eq!(c.inverse_of("masterhub", "K1", "knobpress0", None), Some("MUTE"));
        c.set("masterhub", "K1", "knobpress0", RadioFunction::NrToggle);
        assert_eq!(c.inverse_of("masterhub", "K1", "knobpress0", None), None);
        // Renamed, the layer's inverse goes along.
        c.rename_layer("A", "B", &all);
        assert_eq!(c.inverse_of("masterhub", "K1", "knobpress1", Some("B")), Some("NR_UIT"));
        assert!(c.set_inverse(Some("B"), "K1", "knobpress1", None));
        assert_eq!(c.inverse_of("masterhub", "K1", "knobpress1", Some("B")), None);
        assert!(!c.set_inverse(None, "K1", "knob9", Some("X")), "no mapping there");
        // Not on a PTT, also not from a file.
        c.set("masterhub", "K1", "key4", RadioFunction::Ptt);
        assert!(!c.set_inverse(None, "K1", "key4", Some("X")));
        let (c, unread) = SurfaceConfig::parse("masterhub:K1:key4:ptt\ninverse:K1:key4:X\n");
        assert_eq!((c.inverse_of("masterhub", "K1", "key4", None), unread), (None, vec!["inverse:K1:key4:X".to_string()]));
        for (turn, press) in [("knob2", "knobpress2"), ("dial", "dialpress")] {
            assert_eq!((press_of_turn(turn).as_deref(), turn_of_press(press).as_deref()), (Some(press), Some(turn)));
            assert_eq!((press_of_turn(press), turn_of_press(turn)), (None, None));
        }
    }

    /// The example at the top of this file is what a reader copies, so every line of it has to
    /// read: the block between the two fences, without its `//! `, leaves nothing unread.
    #[test]
    fn the_example_at_the_top_reads_whole() {
        let source = include_str!("mapping.rs").replace("\r\n", "\n");
        let block: Vec<&str> = source
            .lines()
            .skip_while(|l| *l != "//! ```text")
            .skip(1)
            .take_while(|l| *l != "//! ```")
            .map(|l| l.strip_prefix("//! ").unwrap_or(l))
            .collect();
        assert!(block.len() > 10, "the example block was not found: {block:?}");
        let (c, unread) = SurfaceConfig::parse(&(block.join("\n") + "\n"));
        assert!(unread.is_empty(), "{unread:?}");
        assert!(!c.mappings.is_empty());
    }

    #[test]
    fn a_file_reads_back_as_it_was_written() {
        let mut c = SurfaceConfig { ptt_toggle: true, ..Default::default() };
        c.set("masterhub", "MHFD05AA000000000006", "fader2", RadioFunction::VfoAVolume);
        c.set("masterhub", "MHKD15AA000000000008", "key0", RadioFunction::Ptt);
        let (back, unread) = SurfaceConfig::parse(&c.to_text());
        assert_eq!(back, c);
        assert!(unread.is_empty());
    }

    #[test]
    fn a_control_has_one_function() {
        let mut c = SurfaceConfig::default();
        c.set("masterhub", "M1", "key0", RadioFunction::Ptt);
        c.set("masterhub", "M1", "key0", RadioFunction::NrToggle);
        assert_eq!(c.mappings.len(), 1);
        assert_eq!(c.function_of("masterhub", "M1", "key0", None), Some(RadioFunction::NrToggle));
        assert_eq!(c.function_of("masterhub", "M2", "key0", None), None);
    }

    #[test]
    fn a_line_it_cannot_read_is_said_not_dropped() {
        let (c, unread) = SurfaceConfig::parse(
            "# x\n\nmasterhub:M1:key0:ptt\nmasterhub:M1:key1:no_such_function\nmasterhub:M1:key2\noption:ptt_toggle:2\n",
        );
        assert_eq!(c.mappings.len(), 1);
        assert_eq!(
            unread,
            ["masterhub:M1:key1:no_such_function", "masterhub:M1:key2", "option:ptt_toggle:2"]
        );
        assert!(!c.ptt_toggle);
    }

    #[test]
    fn only_what_fits_in_a_line_is_storable() {
        assert!(SurfaceConfig::storable("masterhub", "MHFD05AA000000000006", "fader2"));
        for (d, m, c) in [("masterhub", "", "key0"), ("masterhub", "M:1", "key0"), ("masterhub", "M 1", "key0"), ("mast\nerhub", "M1", "key0")] {
            assert!(!SurfaceConfig::storable(d, m, c), "{d:?} {m:?} {c:?}");
        }
    }

    #[test]
    fn two_lines_for_one_control_are_one_mapping() {
        let (c, unread) = SurfaceConfig::parse("masterhub:M1:key0:ptt\nmasterhub:M1:key0:nr_toggle\n");
        assert!(unread.is_empty());
        assert_eq!(c.mappings.len(), 1);
        assert_eq!(c.function_of("masterhub", "M1", "key0", None), Some(RadioFunction::NrToggle));
    }

    #[test]
    fn a_display_reads_back_and_goes_with_its_mapping() {
        let mut c = SurfaceConfig::default();
        c.set("masterhub", "K1", "knob0", RadioFunction::VfoAVolume);
        c.set_display(None, "K1", "knob0", "P1", "key4");
        c.set_display(None, "K1", "knob0", "D1", "dial");
        let (back, unread) = SurfaceConfig::parse(&c.to_text());
        assert!(unread.is_empty());
        assert_eq!(back, c);
        assert_eq!(c.displays.len(), 1, "one screen per control");
        assert_eq!(c.display_in("K1", "knob0", None).map(|d| d.screen.as_str()), Some("dial"));
        c.remove(0);
        assert!(c.mappings.is_empty() && c.displays.is_empty(), "the screen goes with the mapping");
        let (none, unread) = SurfaceConfig::parse("display:K1:knob0:P1\n");
        assert!(none.displays.is_empty());
        assert_eq!(unread, ["display:K1:knob0:P1"]);
    }

    /// The owner's example: home has Menu on key11, Audio on key1, EQ on key5, a PTT on key0, a
    /// volume knob shown on key4. Audio keeps Menu and the volume screen and empties the rest;
    /// under Audio, Spectrum opens on key5.
    fn tree() -> SurfaceConfig {
        let mut c = SurfaceConfig::default();
        assert!(c.set_layer_key(None, "P1", "key11", "Menu"));
        assert!(c.set_layer_key(None, "P1", "key1", "Audio"));
        assert!(c.set_layer_key(None, "P1", "key5", "EQ"));
        c.set("masterhub", "P1", "key0", RadioFunction::Ptt);
        c.set("masterhub", "K1", "knob0", RadioFunction::VfoAVolume);
        c.set("masterhub", "K1", "knob1", RadioFunction::VfoBVolume);
        c.set_display(None, "K1", "knob0", "P1", "key4");
        c.decide_screen("Audio", "P1", "key11", true);
        c.decide_screen("Audio", "P1", "key4", true);
        c.decide_screen("Audio", "P1", "key0", false);
        c.decide_screen("Audio", "P1", "key5", false);
        c.set_ready("Audio", &all);
        assert!(c.set_layer_key(Some("Audio"), "P1", "key5", "Audio/Spectrum"));
        c
    }

    #[test]
    fn layers_read_back_as_they_were_written() {
        let c = tree();
        let (back, unread) = SurfaceConfig::parse(&c.to_text());
        assert!(unread.is_empty(), "{unread:?}");
        assert_eq!(back, c);
        assert_eq!(c.layers(), ["Audio", "Audio/Spectrum", "EQ", "Menu"]);
    }

    /// What each control does in the owner's example, home, Audio and Spectrum.
    #[test]
    fn a_layer_takes_over_what_was_kept_and_nothing_else() {
        let c = tree();
        let f = |m: &str, k: &str, l| c.slot("masterhub", m, k, l);
        let key = |t: &str| Some(Slot::LayerKey(t.to_string()));
        // home
        assert_eq!(f("P1", "key0", None), Some(Slot::Function(RadioFunction::Ptt)));
        assert_eq!(f("P1", "key5", None), key("EQ"));
        // Audio: its own key stays, Menu and the volume screen (with its knob) are kept,
        // the PTT and EQ are empty, Spectrum is Audio's own key on 5.
        let a = Some("Audio");
        assert_eq!(f("P1", "key1", a), key("Audio"));
        assert_eq!(f("P1", "key11", a), key("Menu"));
        assert_eq!(f("K1", "knob0", a), Some(Slot::Function(RadioFunction::VfoAVolume)));
        assert_eq!(f("P1", "key0", a), None, "a PTT not kept is not there");
        assert_eq!(f("P1", "key5", a), key("Audio/Spectrum"));
        assert_eq!(f("K1", "knob1", a), None, "no screen and not kept: empty, a knob as a key");
        // Spectrum, not yet chosen: only the keys on the way.
        let s = Some("Audio/Spectrum");
        assert_eq!(f("P1", "key1", s), key("Audio"), "the first key is always there");
        assert_eq!(f("P1", "key5", s), key("Audio/Spectrum"));
        assert_eq!(f("P1", "key11", s), None, "not decided: empty");
        assert_eq!(f("K1", "knob1", s), None, "a knob too");
        assert_eq!(f("K1", "knobpress1", s), None, "and its press");
    }

    /// A kept key follows the layer above: a change there shows in the layer (a reference).
    #[test]
    fn a_kept_key_follows_the_layer_above() {
        let mut c = tree();
        c.set("masterhub", "K1", "knob0", RadioFunction::MasterVolume);
        assert_eq!(c.function_of("masterhub", "K1", "knob0", Some("Audio")), Some(RadioFunction::MasterVolume));
    }

    /// The active layer's own key goes one up, a key on the way further up, the first home;
    /// any other key opens its layer.
    #[test]
    fn a_layer_key_goes_in_and_back() {
        let s = Some("Audio/Spectrum");
        assert_eq!(after_layer_key(s, "Audio/Spectrum", parent("Audio/Spectrum")).as_deref(), Some("Audio"));
        assert_eq!(after_layer_key(s, "Audio", parent("Audio")), None);
        assert_eq!(after_layer_key(Some("Audio"), "Menu", parent("Menu")).as_deref(), Some("Menu"));
        assert_eq!(after_layer_key(None, "Audio", parent("Audio")).as_deref(), Some("Audio"));
        assert_eq!(after_layer_key(Some("Audio"), "Audio/Spectrum", parent("Audio/Spectrum")).as_deref(), Some("Audio/Spectrum"));
        assert_eq!(chain(Some("A/B/C")), ["A", "A/B", "A/B/C"]);
        assert_eq!(parent("A/B"), Some("A"));
        assert_eq!(parent("A"), None);
    }

    /// The keys on the way stay what they are: no function and no layer key over them, and a
    /// layer key only opens a layer directly under its own.
    #[test]
    fn the_keys_on_the_way_cannot_be_learned_over() {
        let mut c = tree();
        let s = Some("Audio/Spectrum");
        assert!(!c.set_in(s, "masterhub", "P1", "key1", RadioFunction::NrToggle));
        assert!(!c.set_in(s, "masterhub", "P1", "key5", RadioFunction::NrToggle));
        assert!(!c.set_layer_key(s, "P1", "key1", "Audio/Spectrum/X"));
        assert!(c.set_in(s, "masterhub", "P1", "key3", RadioFunction::NrToggle));
        assert!(!c.set_layer_key(None, "P1", "key7", "Audio/X"), "not a child of the base");
        assert!(!c.set_layer_key(Some("Audio"), "P1", "key7", "Menu/X"));
        assert!(c.set_layer_key(Some("Audio"), "P1", "key7", "Audio/X"));
        // In home, key5 is EQ and can be anything in a layer that keeps nothing there.
        assert!(c.set_in(Some("Audio"), "masterhub", "P1", "key6", RadioFunction::AnfToggle));
    }

    /// A screen emptied in a layer takes the controls shown on it along; the dial is one screen
    /// for its turn and its press.
    #[test]
    fn a_choice_on_a_screen_goes_for_what_is_shown_on_it() {
        let mut c = tree();
        c.decide_screen("Audio/Spectrum", "P1", "key4", false);
        assert_eq!(c.function_of("masterhub", "K1", "knob0", Some("Audio/Spectrum")), None);
        c.decide_screen("Audio/Spectrum", "D1", "dial", true);
        assert!(c.decisions.iter().any(|d| d.layer == "Audio/Spectrum" && d.control == "dialpress" && d.keep));
        assert_eq!(screen_of_control("key12"), Some("key12"));
        assert_eq!(screen_of_control("dialpress"), Some("dial"));
        assert_eq!(screen_of_control("knob0"), None);
        assert_eq!(screen_of_control("key"), None);
        assert_eq!(screen_of_control("strip2"), Some("strip2"), "a zone of the strip");
        assert_eq!(screen_of_control("swipe"), None);
        c.reset_layer("Audio", &all);
        assert!(!c.is_ready(Some("Audio"), &all) && c.is_ready(None, &all));
        assert!(c.decisions.iter().all(|d| d.layer != "Audio"));
    }

    /// A build-34 file reads: its layer keys are the base's, its layers are under the base.
    #[test]
    fn a_file_of_one_level_still_reads() {
        let (c, unread) = SurfaceConfig::parse("layerkey:P1:key0:RX1band\nin:RX1band:masterhub:D1:dial:band_up\nmasterhub:D1:dial:vfo_a_tune\n");
        assert!(unread.is_empty(), "{unread:?}");
        assert_eq!(c.layer_key_of("masterhub", "P1", "key0", None).as_deref(), Some("RX1band"));
        assert_eq!(c.function_of("masterhub", "D1", "dial", Some("RX1band")), Some(RadioFunction::BandUp));
        assert_eq!(c.function_of("masterhub", "D1", "dial", None), Some(RadioFunction::VfoATune));
        assert!(!c.is_ready(Some("RX1band"), &all), "its keys are chosen once");
    }

    #[test]
    fn a_layer_line_that_does_not_fit_is_said() {
        let (c, unread) = SurfaceConfig::parse(
            "layerkey:P1:key0:R X\nin:R X:masterhub:K1:knob0:ptt\nlayerkey:P1:key0\nin:RX1:masterhub:K1:knob0:nothing\nlayerkey:P1:key0:A/B\nin:A:layerkey:P1:key1:C/D\n",
        );
        assert!(c.layer_keys.is_empty() && c.mappings.is_empty());
        assert_eq!(unread.len(), 6, "{unread:?}");
        assert!(SurfaceConfig::layer_name_fits("FT991A") && !SurfaceConfig::layer_name_fits("FT 991A") && !SurfaceConfig::layer_name_fits("A/B"));
    }

    /// Within one layer a layer key wins over a function on the same control, wherever its
    /// line stands; in another layer the control keeps its function.
    #[test]
    fn a_layer_key_wins_in_its_own_layer() {
        let (c, unread) = SurfaceConfig::parse("layerkey:P1:key0:RX1\nmasterhub:P1:key0:ptt\nin:RX1:masterhub:P1:key3:nr_toggle\n");
        assert!(unread.is_empty());
        assert_eq!(c.layer_key_of("masterhub", "P1", "key0", None).as_deref(), Some("RX1"));
        assert!(c.mappings.iter().all(|m| m.control != "key0"));
    }
    /// The owner's example: three volume knobs on keys 4, 5 and 6 under a Volume key, and the
    /// same knobs for something else under a second key, partly on other screens.
    fn groups() -> SurfaceConfig {
        let mut c = tree();
        assert!(c.set_group(None, "Volume", "P1", "key2"));
        assert!(c.add_member("Volume", "K1", "knob0", "P1", "key4", RadioFunction::VfoAVolume));
        assert!(c.add_member("Volume", "K1", "knob1", "P1", "key6", RadioFunction::VfoBVolume));
        assert!(c.add_member("Volume", "K1", "knob2", "P1", "key7", RadioFunction::MasterVolume));
        assert!(c.set_group(None, "Light", "P1", "key3"));
        assert!(c.add_member("Light", "K1", "knob0", "P1", "key8", RadioFunction::RefLevel));
        assert!(c.set_group(None, "Dial", "P1", "key9"));
        assert!(c.add_member("Dial", "D1", "dial", "P1", "key10", RadioFunction::Drive));
        c
    }

    /// A group's key switches it on and off; on, its knobs do its functions and its screens only
    /// show; off, the knobs do their own again. A group with one of the same knobs switches the
    /// other off; one with other knobs stays on beside it.
    #[test]
    fn a_group_key_couples_its_knobs_and_screens() {
        let c = groups();
        let mut on = GroupsOn::default();
        let act = |on: &GroupsOn, m: &str, k: &str, press| c.act("masterhub", m, k, press, None, false, false, on);
        assert_eq!(act(&on, "K1", "knob0", None), Act::Run(RadioFunction::VfoAVolume), "its own while off");
        assert_eq!(act(&on, "K1", "knob2", None), Act::Nothing, "no own function: nothing while off");
        assert_eq!(act(&on, "P1", "key2", Some(true)), Act::Group("Volume".into()));
        assert_eq!(act(&on, "P1", "key2", Some(false)), Act::Nothing);
        on.toggle(&c, "Volume");
        assert_eq!(act(&on, "K1", "knob1", None), Act::Run(RadioFunction::VfoBVolume));
        assert_eq!(act(&on, "K1", "knob2", None), Act::Run(RadioFunction::MasterVolume));
        assert_eq!(c.member_on_screen("masterhub", "P1", "key6", None, &on).map(|m| m.function), Some(RadioFunction::VfoBVolume));
        assert_eq!(act(&on, "P1", "key6", Some(true)), Act::Nothing, "its screens only show");
        let mut ptt = c.clone();
        assert!(!ptt.add_member("Volume", "K1", "knob2", "P1", "key0", RadioFunction::MasterVolume), "a PTT key shows no member");
        // Made by hand all the same: a held PTT is still released.
        ptt.groups.iter_mut().find(|g| g.name == "Volume").expect("the group").members.push(Member {
            knob_module: "K1".into(),
            knob: "knob2".into(),
            screen_module: "P1".into(),
            screen: "key0".into(),
            function: RadioFunction::MasterVolume,
        });
        assert_eq!(ptt.act("masterhub", "P1", "key0", Some(true), None, false, false, &on), Act::Nothing);
        assert_eq!(ptt.act("masterhub", "P1", "key0", Some(false), None, false, false, &on), Act::Run(RadioFunction::Ptt), "a held PTT is released");
        on.toggle(&c, "Dial");
        on.toggle(&c, "Light");
        assert!(!on.is_on("Volume") && on.is_on("Light") && on.is_on("Dial"), "Light shares knob0 with Volume, Dial nothing");
        assert_eq!(act(&on, "K1", "knob0", None), Act::Run(RadioFunction::RefLevel));
        assert_eq!(act(&on, "K1", "knob1", None), Act::Run(RadioFunction::VfoBVolume), "not in Light: its own");
        on.toggle(&c, "Light");
        assert_eq!(act(&on, "K1", "knob0", None), Act::Run(RadioFunction::VfoAVolume), "off: its own again");
        // A layer where the group key is not there: the group does nothing there.
        on.toggle(&c, "Volume");
        assert_eq!(c.turn_function("masterhub", "K1", "knob1", Some("Audio"), &on), None, "not kept there: nothing, not the group's either");
        let mut kept = c.clone();
        kept.decide("Audio", "K1", "knob1", true);
        assert_eq!(kept.turn_function("masterhub", "K1", "knob1", Some("Audio"), &on), Some(RadioFunction::VfoBVolume), "kept: its own");
        assert_eq!(c.member_now("masterhub", "K1", "knob2", Some("Audio"), &on), None);
        assert_eq!(on.drop_module(&c, "P1"), ["Dial", "Volume"]);
        assert!(on.names().is_empty());
        let (back, unread) = SurfaceConfig::parse(&c.to_text());
        assert!(unread.is_empty(), "{unread:?}");
        assert_eq!(back, c);
    }

    /// A group in a layer reads back; learning a function, a layer key or another group on its
    /// key in that layer takes its place, and the other layers keep theirs.
    #[test]
    fn a_group_lives_in_its_layer() {
        let mut c = groups();
        assert!(c.set_group(Some("Audio"), "AudioVol", "P1", "key12"));
        assert!(c.add_member("AudioVol", "K1", "knob1", "P1", "key13", RadioFunction::Vrx1Volume));
        assert_eq!(c.slot("masterhub", "P1", "key12", Some("Audio")), Some(Slot::Group("AudioVol".into())));
        assert_eq!(c.slot("masterhub", "P1", "key12", None), None);
        assert!(c.has_own("P1", "key12", Some("Audio")) && c.layers().contains(&"Audio".to_string()));
        let (back, unread) = SurfaceConfig::parse(&c.to_text());
        assert!(unread.is_empty(), "{unread:?}");
        assert_eq!(back, c);
        assert!(c.set_in(Some("Audio"), "masterhub", "P1", "key12", RadioFunction::NrToggle));
        assert!(c.group_named("AudioVol").is_none());
        assert!(c.set_layer_key(None, "P1", "key3", "Light2"));
        assert!(c.group_named("Light").is_none() && c.group_named("Volume").is_some());
        assert!(c.set_group(None, "Volume2", "P1", "key2"));
        assert!(c.group_named("Volume").is_none(), "another group on its key");
        assert!(c.set_group(None, "Volume2", "P1", "key14"), "a group gets a new key");
        let keys = |c: &SurfaceConfig| c.group_named("Volume2").map(|g| g.keys.iter().map(|k| (k.layer.clone(), k.control.clone())).collect::<Vec<_>>());
        assert_eq!(keys(&c), Some(vec![(None, "key14".to_string())]), "one key per layer");
        assert_eq!(c.slot("masterhub", "P1", "key2", None), None);
    }

    /// One group can have a key in more than one layer: the same members, on or off the same;
    /// the file has a line per key and its members once; a key learned again in a layer replaces
    /// its key there; a key that becomes something else goes, and the group goes with its last.
    #[test]
    fn a_group_has_a_key_in_more_than_one_layer() {
        let (mut c, unread) = SurfaceConfig::parse(
            "option:layered_displays:1\n\
             layerkey:P1:key10:menu\n\
             masterhub:K1:knob0:vfo_a_volume\n\
             group:Vol:P1:key5\n\
             member:Vol:K1:knob0:P1:key6:vfo_b_volume\n",
        );
        assert!(unread.is_empty(), "{unread:?}");
        assert!(c.set_group(Some("menu"), "Vol", "P1", "key3"), "the same group in menu");
        assert_eq!(c.groups.len(), 1);
        assert_eq!(c.slot("masterhub", "P1", "key5", None), Some(Slot::Group("Vol".into())));
        assert_eq!(c.slot("masterhub", "P1", "key3", Some("menu")), Some(Slot::Group("Vol".into())));
        let mut on = GroupsOn::default();
        on.toggle(&c, "Vol");
        for layer in [None, Some("menu")] {
            assert_eq!(c.turn_function("masterhub", "K1", "knob0", layer, &on), Some(RadioFunction::VfoBVolume), "{layer:?}");
        }
        let text = c.to_text();
        assert!(text.contains("group:Vol:P1:key5\n") && text.contains("in:menu:group:Vol:P1:key3\n"), "{text}");
        assert_eq!(text.matches("member:Vol:").count(), 1, "its members once");
        let (back, unread) = SurfaceConfig::parse(&text);
        assert!(unread.is_empty(), "{unread:?}");
        assert_eq!(back, c);
        assert!(c.set_group(Some("menu"), "Vol", "P1", "key4"), "learned again in menu");
        assert_eq!(c.groups[0].keys.len(), 2, "one key per layer");
        assert_eq!(c.slot("masterhub", "P1", "key4", Some("menu")), Some(Slot::Group("Vol".into())));
        assert_ne!(c.slot("masterhub", "P1", "key3", Some("menu")), Some(Slot::Group("Vol".into())));
        assert!(c.set_back_key("menu", "P1", "key4"), "menu's group key becomes its back key");
        assert_eq!(c.group_named("Vol").map(|g| g.keys.len()), Some(1), "that key went, the base's stays");
        c.remove_back_key("menu", &all);
        assert!(c.set_group(Some("menu"), "Vol", "P1", "key4"));
        assert_eq!(c.groups[0].keys.len(), 2);
        c.remove_group_key(0, Some("menu"));
        assert_eq!(c.groups[0].keys.len(), 1, "menu's key went, the base's stays");
        assert!(c.set_group(Some("menu"), "Vol", "P1", "key4"));
        assert!(c.set_in(None, "masterhub", "P1", "key5", RadioFunction::NrToggle), "the base key becomes a function");
        assert_eq!(c.group_named("Vol").map(|g| g.keys.len()), Some(1), "menu's key stays");
        assert!(c.set_layer_key(Some("menu"), "P1", "key4", "menu/sub"), "and menu's becomes a layer key");
        assert!(c.group_named("Vol").is_none(), "the group went with its last key");
    }

    /// A group only gives what a turning control takes (never a PTT), not on a key on the way,
    /// and lines that do not fit are said.
    #[test]
    fn a_group_is_refused_what_a_knob_cannot_do() {
        let mut c = groups();
        assert!(!c.add_member("Volume", "K1", "knob0", "P1", "key4", RadioFunction::Ptt));
        assert!(!c.add_member("Volume", "K1", "knob0", "P1", "key4", RadioFunction::NrToggle));
        assert!(!c.add_member("Nothing", "K1", "knob0", "P1", "key4", RadioFunction::Drive));
        assert!(!c.set_group(Some("Audio/Spectrum"), "X", "P1", "key1"), "on the way");
        assert!(!c.add_member("Volume", "K1", "knob0", "P1", "key2", RadioFunction::Drive), "its own key");
        assert!(!c.add_member("Volume", "K1", "knob0", "P1", "key3", RadioFunction::Drive), "another group's key");
        assert!(!c.add_member("Volume", "K1", "knob0", "P1", "key11", RadioFunction::Drive), "a layer key");
        let mut d = c.clone();
        assert!(d.set_layer_key(None, "D1", "dialpress", "Tune"));
        assert!(!d.add_member("Volume", "K1", "knob0", "D1", "dial", RadioFunction::Drive), "the dial whose press is a layer key");
        let (old, unread) = SurfaceConfig::parse("select:P1:key2:K1:knob0:drive
in:Menu:select:P1:key3:K1:knob0:drive
");
        assert!(old.groups.is_empty() && unread.len() == 2, "a chooser of build 36 is said, not read: {unread:?}");
        assert!(c.add_member("Volume", "K1", "knob0", "P1", "key6", RadioFunction::Drive));
        let v = c.group_named("Volume").unwrap();
        assert_eq!(v.members.len(), 2, "same knob and same screen replaced: {:?}", v.members);
        let (none, unread) = SurfaceConfig::parse("group:A B:P1:key2
group:V:P1:key2
member:V:K1:knob0:P1:key4:ptt
member:W:K1:knob0:P1:key4:drive
member:V:K1:knob0:P1
");
        assert_eq!(none.groups.len(), 1);
        assert!(none.groups[0].members.is_empty());
        assert_eq!(unread.len(), 4, "{unread:?}");
    }

    /// Each key that opens a layer on the way stays one, so with two keys for one layer the way
    /// back is on either.
    #[test]
    fn every_key_of_a_layer_on_the_way_stays_one() {
        let mut c = tree();
        assert!(c.set_layer_key(None, "P2", "key1", "Audio"));
        let s = Some("Audio/Spectrum");
        assert_eq!(c.slot("masterhub", "P2", "key1", s), Some(Slot::LayerKey("Audio".into())));
        assert_eq!(c.slot("masterhub", "P1", "key1", s), Some(Slot::LayerKey("Audio".into())));
        assert!(c.is_opener_on_chain("P2", "key1", s));
        assert_eq!(c.layer_key_of("masterhub", "P2", "key1", s).as_deref(), Some("Audio"));
    }

    /// A screen chosen for a control in the base, after a layer was set up, changes nothing in
    /// that layer: what the control does there stays, and it shows on the base's screen where it
    /// does the base's function.
    #[test]
    fn a_screen_chosen_later_changes_no_layer() {
        let mut c = tree();
        c.decide("Audio", "K1", "knob1", true);
        c.decide("Audio/Spectrum", "K1", "knob1", true);
        assert!(c.set_layer_key(None, "P2", "key1", "Bare"));
        for screen in ["key4", "key5", "key1"] {
            c.set_display(None, "K1", "knob1", "P1", screen);
            for layer in [Some("Audio"), Some("Audio/Spectrum")] {
                assert_eq!(c.function_of("masterhub", "K1", "knob1", layer), Some(RadioFunction::VfoBVolume), "{screen} {layer:?}");
                assert_eq!(c.display_now("K1", "knob1", layer).map(|d| d.screen.as_str()), Some(screen), "kept from the base");
            }
            // Not kept: empty, and it stays so.
            assert_eq!(c.function_of("masterhub", "K1", "knob1", Some("Bare")), None, "{screen}");
            assert_eq!(c.display_now("K1", "knob1", Some("Bare")), None, "{screen}");
        }
        let mut d = tree();
        assert!(d.set_layer_key(None, "D1", "dialpress", "Tune"));
        assert_eq!(d.function_of("masterhub", "K1", "knob1", Some("Tune")), None, "not kept");
        d.set_display(None, "K1", "knob1", "D1", "dial");
        assert_eq!(d.function_of("masterhub", "K1", "knob1", Some("Tune")), None, "a screen on the opener's dial keeps nothing");
        // Kept by a choice (Audio keeps key4 and with it knob0): the base's screen goes along.
        assert_eq!(c.display_now("K1", "knob0", Some("Audio")).map(|d| d.screen.as_str()), Some("key4"));
        assert_eq!(c.display_now("K1", "knob0", Some("Audio/Spectrum")), None, "Spectrum did not keep it: nothing, nor its screen");
    }

    /// A control with a function of its own in a layer shows on that layer's screen, or nowhere:
    /// the base's screen is the base's.
    #[test]
    fn a_layer_has_its_own_screens() {
        let mut c = tree();
        assert!(c.set_in(Some("Audio"), "masterhub", "K1", "knob0", RadioFunction::RitOffset));
        assert_eq!(c.display_now("K1", "knob0", None).map(|d| d.screen.as_str()), Some("key4"));
        assert_eq!(c.display_now("K1", "knob0", Some("Audio")), None, "not the base's");
        assert!(c.set_display(Some("Audio"), "K1", "knob0", "P1", "key6"));
        assert_eq!(c.display_now("K1", "knob0", Some("Audio")).map(|d| d.screen.as_str()), Some("key6"));
        assert_eq!(c.display_now("K1", "knob0", None).map(|d| d.screen.as_str()), Some("key4"), "the base unchanged");
        let (back, unread) = SurfaceConfig::parse(&c.to_text());
        assert!(unread.is_empty(), "{unread:?}");
        assert_eq!(back.to_text(), c.to_text());
        let i = c.mappings.iter().position(|m| m.layer.as_deref() == Some("Audio") && m.control == "knob0").unwrap();
        c.remove(i);
        assert!(c.display_in("K1", "knob0", Some("Audio")).is_none(), "its screen goes with it");
        assert!(c.display_in("K1", "knob0", None).is_some(), "the base's stays");
    }

    /// Chosen again, a screen with something of its own in the layer is still to choose while a
    /// control shown on it, or the dial's turn, has something above; so they are not emptied
    /// unasked. A screen whose own part is all there is, is not.
    #[test]
    fn a_screen_chosen_again_keeps_what_is_shown_on_it() {
        let mut c = tree();
        c.set_display(None, "K1", "knob1", "P1", "key6");
        c.decide_screen("Audio", "P1", "key6", true);
        assert!(c.set_in(Some("Audio"), "masterhub", "P1", "key6", RadioFunction::NrToggle));
        c.reset_layer("Audio", &all);
        assert!(c.to_choose("masterhub", "Audio", "P1", "key6", &["key6"]), "knob1 is shown on it");
        c.decide_screen("Audio", "P1", "key6", true);
        c.set_ready("Audio", &all);
        assert_eq!(c.function_of("masterhub", "K1", "knob1", Some("Audio")), Some(RadioFunction::VfoBVolume));
        assert_eq!(c.function_of("masterhub", "P1", "key6", Some("Audio")), Some(RadioFunction::NrToggle), "its own stays");
        // The dial: a layer key on its press in the layer, its turn from above.
        c.set("masterhub", "D1", "dial", RadioFunction::VfoATune);
        assert!(c.set_layer_key(Some("Audio"), "D1", "dialpress", "Audio/X"));
        c.reset_layer("Audio", &all);
        assert!(c.to_choose("masterhub", "Audio", "D1", "dial", &["dial", "dialpress"]));
        // Only its own: nothing to choose.
        c.set_in(Some("Audio"), "masterhub", "P1", "key9", RadioFunction::AnfToggle);
        assert!(!c.to_choose("masterhub", "Audio", "P1", "key9", &["key9"]));
        assert!(!c.to_choose("masterhub", "Audio", "P1", "key1", &["key1"]), "on the way");
        assert!(c.to_choose("masterhub", "Audio", "P1", "key0", &["key0"]), "the PTT from above");
        c.set_in(Some("Audio"), "masterhub", "P1", "key0", RadioFunction::NrToggle);
        assert!(!c.to_choose("masterhub", "Audio", "P1", "key0", &["key0"]), "its own over the PTT from above: nothing to choose");
    }

    /// While a layer is set up only the keys on the way work; a press on a screen to choose
    /// chooses, anything else (a PTT key too, a turn too) does nothing.
    #[test]
    fn a_layer_being_set_up_only_chooses() {
        let c = tree();
        let s = Some("Audio/Spectrum");
        let none = GroupsOn::default();
        assert_eq!(c.act("masterhub", "P1", "key0", Some(true), Some("Audio"), true, true, &none), Act::Choose);
        assert_eq!(c.act("masterhub", "P1", "key0", Some(true), Some("Audio"), true, false, &none), Act::Nothing);
        assert_eq!(c.act("masterhub", "P1", "key0", Some(false), Some("Audio"), true, true, &none), Act::Nothing);
        assert_eq!(c.act("masterhub", "K1", "knob1", None, s, true, false, &none), Act::Nothing);
        assert_eq!(c.act("masterhub", "P1", "key1", Some(true), s, true, false, &none), Act::Layer(None), "home");
        assert_eq!(c.act("masterhub", "P1", "key5", Some(true), s, true, false, &none), Act::Layer(Some("Audio".into())));
        assert_eq!(c.act("masterhub", "P1", "key0", Some(true), None, false, false, &none), Act::Run(RadioFunction::Ptt));
        assert_eq!(c.act("masterhub", "P1", "key0", Some(true), Some("Audio"), false, false, &none), Act::Nothing, "not kept");
    }

    /// A layer key and a function learned in one layer leave the other layers alone.
    #[test]
    fn learning_in_a_layer_leaves_the_others() {
        let mut c = tree();
        c.set("masterhub", "P1", "key6", RadioFunction::NrToggle);
        assert!(c.set_layer_key(Some("Audio"), "P1", "key6", "Audio/X"));
        assert_eq!(c.function_of("masterhub", "P1", "key6", None), Some(RadioFunction::NrToggle));
        assert!(c.set_in(Some("Audio"), "masterhub", "P1", "key11", RadioFunction::AnfToggle));
        assert_eq!(c.layer_key_of("masterhub", "P1", "key11", None).as_deref(), Some("Menu"), "home keeps Menu");
    }

    /// A group key or layer key is never learned on the screen of a member (it would be
    /// swallowed while the group is on, and the group could not go off); and should one be
    /// there anyway, its press still works.
    #[test]
    fn the_key_of_a_group_is_never_swallowed_by_it() {
        let mut c = groups();
        assert!(!c.set_group(None, "Volume", "P1", "key4"), "its own member screen");
        assert!(!c.set_group(None, "Other", "P1", "key8"), "a member screen of another group");
        assert!(!c.set_layer_key(None, "P1", "key7", "Extra"), "a layer key on a member screen");
        assert!(c.add_member("Light", "K1", "knob1", "D1", "dial", RadioFunction::Drive));
        assert!(!c.set_group(None, "Other", "D1", "dialpress"), "the dial shows a member");
        assert!(c.set_group(None, "Other", "P1", "key12"));
        assert_eq!(c.group_named("Volume").map(|g| g.keys[0].control.as_str()), Some("key2"));
        // Put there by hand: the press still switches the group off.
        let mut d = groups();
        d.groups[0].members.push(Member {
            knob_module: "K2".into(),
            knob: "knob0".into(),
            screen_module: "P1".into(),
            screen: "key2".into(),
            function: RadioFunction::Drive,
        });
        let mut on = GroupsOn::default();
        on.toggle(&d, "Volume");
        assert_eq!(d.act("masterhub", "P1", "key2", Some(true), None, false, false, &on), Act::Group("Volume".into()));
        // A group that gets a new key keeps its members.
        let mut e = groups();
        assert!(e.set_group(None, "Volume", "P1", "key14"));
        assert_eq!(e.group_named("Volume").map(|g| g.members.len()), Some(3));
    }

    /// After a change of the couplings only groups that exist stay on, never two with one knob,
    /// so a group made again under the same name is off until its key is pressed.
    #[test]
    fn a_change_leaves_no_group_on_that_should_not_be() {
        let mut c = groups();
        let mut on = GroupsOn::default();
        on.toggle(&c, "Volume");
        on.toggle(&c, "Dial");
        let v = c.groups.iter().position(|g| g.name == "Volume").unwrap();
        c.remove_group_key(v, None);
        assert_eq!(on.tidy(&c), ["Volume"]);
        assert!(c.set_group(None, "Volume", "P1", "key2"));
        assert!(c.add_member("Volume", "K1", "knob1", "P1", "key6", RadioFunction::VfoBVolume));
        assert!(on.tidy(&c).is_empty());
        assert!(!on.is_on("Volume") && on.is_on("Dial"));
        on.toggle(&c, "Volume");
        assert!(c.add_member("Dial", "K1", "knob1", "P1", "key13", RadioFunction::Drive), "Dial now shares knob1 with Volume");
        assert_eq!(on.tidy(&c), ["Volume"], "the one switched on first stays");
        assert!(on.tidy(&c).is_empty(), "twice: nothing more");
        // A member learned again keeps its place, so what shows first on a screen stays first.
        assert!(c.add_member("Dial", "D1", "dial", "P1", "key10", RadioFunction::VfoATune));
        assert_eq!(c.group_named("Dial").map(|g| g.members[0].knob.as_str()), Some("dial"));
    }

    /// The owner's panel: home has a rotor on knob1 (turn and press) and knob0 in a Volume group,
    /// both knobs shown on key14; menu empties key14. A knob press follows its knob there.
    fn panel() -> SurfaceConfig {
        let mut c = SurfaceConfig::default();
        c.set("masterhub", "K1", "knob1", RadioFunction::RotorTarget);
        c.set("masterhub", "K1", "knobpress1", RadioFunction::RotorGo);
        c.set_display(None, "K1", "knob1", "P1", "key14");
        c.set_display(None, "K1", "knob0", "P1", "key14");
        assert!(c.set_layer_key(None, "P1", "key10", "menu"));
        assert!(c.set_group(None, "volume", "P1", "key13"));
        assert!(c.add_member("volume", "K1", "knob0", "P1", "key5", RadioFunction::VfoAVolume));
        c.decide_screen("menu", "P1", "key14", false);
        c.decide_screen("menu", "P1", "key13", false);
        c.set_ready("menu", &all);
        assert!(c.set_in(Some("menu/RX1"), "masterhub", "K1", "knob1", RadioFunction::FilterWiden));
        c
    }

    #[test]
    fn a_knob_press_follows_its_knob() {
        let c = panel();
        let m = Some("menu");
        for k in ["knob0", "knobpress0", "knob1", "knobpress1", "knob2", "knobpress2"] {
            assert_eq!(c.slot("masterhub", "K1", k, m), None, "{k} does nothing in menu");
        }
        assert_eq!(c.function_of("masterhub", "K1", "knobpress1", None), Some(RadioFunction::RotorGo), "home keeps it");
        assert_eq!(c.function_of("masterhub", "K1", "knob1", Some("menu/RX1")), Some(RadioFunction::FilterWiden));
        assert_eq!(c.slot("masterhub", "K1", "knobpress1", Some("menu/RX1")), None, "its own turn there, no press");
        let mut e = SurfaceConfig::default();
        e.set("masterhub", "K1", "knob1", RadioFunction::RotorTarget);
        e.set("masterhub", "K1", "knobpress1", RadioFunction::RotorGo);
        e.set_display(None, "K1", "knob1", "P1", "key14");
        assert!(e.to_choose("masterhub", "menu", "P1", "key14", &["key14"]), "a press above makes its knob's screen one to choose");
    }

    /// Where a knob shows: its own screen, or while it works in a group only the member's screen.
    #[test]
    fn a_knob_in_a_group_shows_only_on_its_member_screen() {
        let c = panel();
        let mut on = GroupsOn::default();
        let ends = |l: &[(String, String, String, String)]| -> Vec<(String, String)> {
            l.iter().map(|x| (x.1.clone(), x.3.clone())).collect()
        };
        // knob0 has no function of its own, so its screen shows nothing until the group is on.
        let off = vec![("knob1".to_string(), "key14".to_string())];
        assert_eq!(ends(&c.links("masterhub", None, &on)), off);
        on.toggle(&c, "volume");
        assert_eq!(ends(&c.links("masterhub", None, &on)), vec![("knob1".to_string(), "key14".to_string()), ("knob0".to_string(), "key5".to_string())]);
        assert!(ends(&c.links("masterhub", Some("menu"), &on)).is_empty(), "the group key is not there in menu, and menu empties knob1");
    }

    /// Only a turning control shows on another screen: a key, a knob press or the dial press has
    /// its own (the owner's NR key that showed on the RX1 audio key). A `led` line sets a
    /// control's brightness 0..=100 and reads back; without one it is the measured 60.
    #[test]
    fn a_key_shows_on_its_own_screen_only() {
        let mut c = SurfaceConfig::default();
        assert!(!c.set_display(None, "P1", "key5", "P1", "key11"));
        assert!(!c.set_display(None, "K1", "knobpress1", "P1", "key11"));
        assert!(!c.set_display(None, "D1", "dialpress", "P1", "key11"));
        assert!(c.set_display(None, "D1", "dial", "P1", "key5"));
        assert!(c.set_display(None, "K1", "knob1", "P1", "key14"));
        assert!(c.set_display(None, "F1", "fader2", "P1", "key3"));
        assert_eq!(c.displays.len(), 3);
        c.set_brightness(None, "K1", "knob1", 80.0);
        c.set_brightness(None, "K1", "knob1", 0.0);
        assert_eq!((c.brightness("K1", "knob1", None), c.brightness("K1", "knob0", None)), (0.0, LED_BRIGHTNESS as f32));
        let (back, unread) = SurfaceConfig::parse(&c.to_text());
        assert!(unread.is_empty(), "{unread:?}");
        assert_eq!(back, c);
        let (old, unread) = SurfaceConfig::parse("display:P1:key5:P1:key11
led:K1:knob0:101
led:K1:knob0:x
led:K1:knob2:100
");
        assert!(old.displays.is_empty() && unread.len() == 3, "{unread:?}");
        assert_eq!(old.brightness("K1", "knob2", None), 100.0);
    }

    /// A layer has its own LED brightness or takes the one above; below 1 it goes in tenths and
    /// the module gets 1 with its colour dimmed.
    #[test]
    fn an_led_has_its_brightness_per_layer_and_below_one() {
        let (c, unread) = SurfaceConfig::parse("led:K1:knob0:20\nin:A:led:K1:knob0:0.3\nin:A/B:led:K1:knob1:5\n");
        assert!(unread.is_empty(), "{unread:?}");
        assert_eq!(c.brightness("K1", "knob0", None), 20.0);
        assert_eq!(c.brightness("K1", "knob0", Some("A")), 0.3);
        assert_eq!(c.brightness("K1", "knob0", Some("A/B")), 0.3, "from the layer above");
        assert_eq!(c.brightness("K1", "knob1", Some("A")), LED_BRIGHTNESS as f32);
        assert_eq!(c.brightness("K1", "knob1", Some("A/B")), 5.0);
        let (back, unread) = SurfaceConfig::parse(&c.to_text());
        assert!(unread.is_empty(), "{unread:?}");
        assert_eq!(back.to_text(), c.to_text());
        assert!(c.to_text().contains("in:A:led:K1:knob0:0.3\n"));
        assert_eq!(super::led_output(0.3), (1, 0.3));
        assert_eq!(super::led_output(0.0), (0, 1.0));
        assert_eq!(super::led_output(20.0), (20, 1.0));
        assert_eq!(super::led_output(250.0), (100, 1.0));
        let (bad, unread) = SurfaceConfig::parse("led:K1:knob0:-1\nled:K1:knob0:NaN\nin:A:led:K1:knob0:x\n");
        assert!(bad.leds.is_empty() && unread.len() == 3, "{unread:?}");
    }

    /// A place of a swipe list moved or taken away never brings what keys a transmitter onto a
    /// member's screen (members belong to no layer): with the group's member on a strip, the TUNE
    /// on another place of the list does not move there, nor up there when a place before it goes;
    /// both refused and nothing changed, a move that lands it elsewhere still done. Twice.
    #[test]
    fn a_place_never_brings_a_tune_onto_a_member_s_screen() {
        let text = "in:L:n4pro:N4:knob1:drive\nin:L:n4pro:N4:knob2:tx_gain\nin:L:n4pro:N4:knob3:nr_level\n\
                    in:L:n4pro:N4:strip2:tune_toggle\nin:L:n4pro:N4:knob5:master_volume\nin:L:n4pro:N4:strip5:tune_toggle\n\
                    group:G:P1:key2\nmember:G:N4:knob0:N4:strip1:rx1_volume\nready:L\n";
        let (start, unread) = SurfaceConfig::parse(text);
        assert!(unread.is_empty(), "{unread:?}");
        assert_eq!(start.swipe_list("N4", Some("L")).map(|l| l.places), Some(vec![0, 1, 2, 3, 4, 5]));
        let mut c = start.clone();
        for pass in 0..2 {
            assert!(!c.move_place("N4", Some("L"), 5, 1), "pass {pass}: the TUNE of strip5 onto strip1");
            assert!(!c.move_place("N4", Some("L"), 2, 1), "pass {pass}: the TUNE of strip2 onto strip1");
            assert!(!c.remove_place("N4", Some("L"), 1), "pass {pass}: the place before it goes, strip2 up to strip1");
            assert_eq!(c, start, "pass {pass}: nothing changed");
            assert!(c.move_place("N4", Some("L"), 3, 4), "pass {pass}: a move that brings no TUNE there");
            assert!(c.mappings.iter().all(|m| !(m.function.transmits().is_some() && c.is_member_screen(&m.module, &m.control))), "pass {pass}");
            assert!(c.move_place("N4", Some("L"), 4, 3), "pass {pass}: back");
            assert_eq!(c, start, "pass {pass}: as it was");
        }
    }

    /// A place of an N4 Pro's swipe list moved to another place takes all its layer has there
    /// along, the places between moving up one; the base, a knob that keeps its place, another
    /// layer and a ring's brightness stay. Moved back it is as it was. No list, no such place or no move: refused. Twice.
    #[test]
    fn a_place_of_the_swipe_list_moves_with_all_it_has() {
        let text = "back:L:N4:knobpress0\nin:L:n4pro:N4:knob1:drive\nin:L:n4pro:N4:knob2:tx_gain\n\
                    in:L:n4pro:N4:knob4:nr_level\nin:L:n4pro:N4:knobpress4:nr_toggle\nin:L:display:N4:knob4:N4:strip4\n\
                    in:L:view:N4:strip4:waterfall\nin:L:led:N4:knob3:50\nin:L:n4pro:N4:knob5:master_volume\n\
                    n4pro:N4:knob4:vfo_a_volume\nin:K:n4pro:N4:knob4:drive\nin:L:keep:N4:strip4\n\
                    in:L:n4pro:N5:knob4:rx2_nr_level\n";
        let (start, unread) = SurfaceConfig::parse(text);
        assert!(unread.is_empty(), "{unread:?}");
        assert_eq!(start.swipe_list("N4", Some("L")).map(|l| l.places), Some(vec![1, 2, 3, 4, 5]));
        let mut c = start.clone();
        for pass in 0..2 {
            // A key into a layer on a place of the list (only a hand-written file can put it
            // there): no place moves or goes, the last one neither (it moves nothing first).
            let (mut keyed, unread) = SurfaceConfig::parse(&format!("{text}in:L:layerkey:N4:knobpress5:L/X\n"));
            assert!(unread.is_empty(), "{unread:?}");
            let before = keyed.clone();
            assert!(!keyed.move_place("N4", Some("L"), 3, 0), "pass {pass}: a layer key on the list");
            assert!(!keyed.remove_place("N4", Some("L"), 0), "pass {pass}: nor taken away");
            assert!(!keyed.remove_place("N4", Some("L"), 4), "pass {pass}: nor the last one");
            assert_eq!(keyed, before, "pass {pass}");
            assert!(c.move_place("N4", Some("L"), 3, 0), "pass {pass}");
            let f = |c: &SurfaceConfig, k: &str| c.function_of(crate::n4pro::DEVICE, "N4", k, Some("L"));
            assert_eq!(
                [f(&c, "knob1"), f(&c, "knobpress1"), f(&c, "knob2"), f(&c, "knob3"), f(&c, "knob4"), f(&c, "knob5")],
                [Some(RadioFunction::NrLevel), Some(RadioFunction::NrToggle), Some(RadioFunction::Drive), Some(RadioFunction::TxGain), None, Some(RadioFunction::MasterVolume)],
                "pass {pass}: the fourth place first, the others up one"
            );
            let text = c.to_text();
            for line in ["in:L:display:N4:knob1:N4:strip1\n", "in:L:view:N4:strip1:waterfall\n", "in:L:led:N4:knob3:50\n", "back:L:N4:knobpress0\n", "n4pro:N4:knob4:vfo_a_volume\n", "in:K:n4pro:N4:knob4:drive\n", "in:L:keep:N4:strip1\n", "in:L:n4pro:N5:knob4:rx2_nr_level\n"] {
                assert!(text.contains(line), "pass {pass}: {line} in\n{text}");
            }
            assert!(c.move_place("N4", Some("L"), 0, 3), "pass {pass}: back");
            assert_eq!(SurfaceConfig::parse(&c.to_text()).0.to_text(), start.to_text(), "pass {pass}: as it was");
            let before = c.clone();
            assert!(!c.move_place("N4", Some("L"), 2, 2), "pass {pass}: no move");
            assert!(!c.move_place("N4", Some("L"), 0, 5), "pass {pass}: no such place");
            assert!(!c.move_place("N4", Some("M"), 0, 1), "pass {pass}: no list");
            assert_eq!(c, before, "pass {pass}: nothing changed");
        }
    }

    /// A place of the swipe list taken away takes all its layer has on it, the places after it
    /// moving up one; the base, another layer and a ring's brightness stay. The last place, and
    /// one in the middle. No list or no such place: refused. Twice.
    #[test]
    fn a_place_of_the_swipe_list_goes_with_all_it_has() {
        let text = "back:L:N4:knobpress0\nin:L:n4pro:N4:knob1:drive\nin:L:n4pro:N4:knob2:tx_gain\n\
                    in:L:n4pro:N4:knob4:nr_level\nin:L:n4pro:N4:knobpress4:nr_toggle\nin:L:display:N4:knob4:N4:strip4\n\
                    in:L:view:N4:strip4:waterfall\nin:L:led:N4:knob3:50\nin:L:n4pro:N4:knob5:master_volume\n\
                    n4pro:N4:knob4:vfo_a_volume\nin:K:n4pro:N4:knob4:drive\nin:K:n4pro:N4:knob5:tx_gain\n\
                    in:L:display:K1:knob0:N4:strip4\nin:L:keep:N4:strip4\nin:L:n4pro:N5:knob5:tx_gain\n";
        for pass in 0..2 {
            let mut c = SurfaceConfig::parse(text).0;
            let f = |c: &SurfaceConfig, k: &str| c.function_of(crate::n4pro::DEVICE, "N4", k, Some("L"));
            // The fourth place (knob4) from the middle: knob5's comes in its place.
            assert!(c.remove_place("N4", Some("L"), 3), "pass {pass}");
            assert_eq!([f(&c, "knob4"), f(&c, "knobpress4"), f(&c, "knob5"), f(&c, "knob1")], [Some(RadioFunction::MasterVolume), None, None, Some(RadioFunction::Drive)], "pass {pass}");
            let out = c.to_text();
            for gone in ["in:L:display:", "in:L:view:", "in:L:keep:", "nr_level", "nr_toggle"] {
                assert!(!out.contains(gone), "pass {pass}: {gone} gone\n{out}");
            }
            // Another module's control on the number that goes is its own.
            for kept in ["in:L:led:N4:knob3:50\n", "back:L:N4:knobpress0\n", "n4pro:N4:knob4:vfo_a_volume\n", "in:K:n4pro:N4:knob4:drive\n", "in:K:n4pro:N4:knob5:tx_gain\n", "in:L:n4pro:N5:knob5:tx_gain\n"] {
                assert!(out.contains(kept), "pass {pass}: {kept} kept\n{out}");
            }
            // The last place: no other moves. Past the four knobs nothing is left, so no list.
            assert!(c.remove_place("N4", Some("L"), 3), "pass {pass}: the last");
            assert_eq!((f(&c, "knob4"), c.swipe_list("N4", Some("L"))), (None, None), "pass {pass}");
            let before = c.clone();
            assert!(!c.remove_place("N4", Some("L"), 0), "pass {pass}: no list");
            assert!(!c.remove_place("N4", Some("M"), 0), "pass {pass}: no layer");
            assert_eq!(c, before, "pass {pass}");
        }
    }

    /// A module's place in the drawing of its panel is kept as its `spot` line, written with the
    /// lines of its own panel and read back the same; a place past `SPOT_MOST` or not a number is
    /// not read, and a new place takes the old one's line. Twice.
    #[test]
    fn a_module_keeps_its_place_in_the_drawing() {
        let mut text = String::from("spot:K1:3:2
spot:S6:0:0
");
        for pass in 0..2 {
            let (mut c, unread) = SurfaceConfig::parse(&text);
            assert!(unread.is_empty(), "pass {pass}: {unread:?}");
            assert_eq!((c.spot("K1"), c.spot("S6"), c.spot("D1")), (Some((3, 2)), Some((0, 0)), None), "pass {pass}");
            assert!(c.modules().contains(&"K1".to_string()), "pass {pass}: a module named by its place");
            let by_panel = c.to_text_by_panel(&["M".into(), "S".into()], &|m| Some(if m == "S6" { "S" } else { "M" }.to_string()), &|p| p.to_string());
            assert!(by_panel.contains("\n# M\nspot:K1:3:2\n") && by_panel.contains("\n# S\nspot:S6:0:0\n"), "pass {pass}: {by_panel}");
            c.set_spot("K1", 5, 1);
            c.set_spot("D1", 900, 7);
            c.set_spot("D2", SPOT_MOST + 9, 7);
            assert_eq!((c.spot("K1"), c.spot("D1"), c.spot("D2"), c.spots.len()), (Some((5, 1)), Some((900, 7)), Some((SPOT_MOST, 7)), 4), "pass {pass}: one line each, past 255, held in");
            let back = SurfaceConfig::parse(&c.to_text()).0;
            assert_eq!((back.spot("K1"), back.spot("D1"), back.spot("D2")), (Some((5, 1)), Some((900, 7)), Some((SPOT_MOST, 7))), "pass {pass}");
            text = "spot:K1:3:2\nspot:S6:0:0\n".to_string();
        }
        let (bad, unread) = SurfaceConfig::parse(&format!("spot:K1:{}:0\nspot:K1:x:1\nspot:K1:-1:1\nspot:K1:2\n", SPOT_MOST + 1));
        assert!(bad.spots.is_empty() && unread.len() == 4, "{unread:?}");
    }

    /// A panel's screens have one brightness for every layer, written with the lines of its own
    /// panel; a value out of range is refused, and the ring of the base is named only when it is
    /// out. Twice.
    #[test]
    fn a_panel_keeps_the_brightness_of_its_screens() {
        let mut text = String::from("screen:K1:60\noption:base_ring_off:1\nscreen:S6:5\n");
        for _ in 0..2 {
            let (c, unread) = SurfaceConfig::parse(&text);
            assert!(unread.is_empty(), "{unread:?}");
            assert_eq!((c.screen_brightness("K1"), c.screen_brightness("S6"), c.screen_brightness("D1")), (Some(60), Some(5), None));
            assert_eq!(c.base_ring, Some(0), "also as it was written before");
            text = c.to_text_by_panel(&["M".into(), "S".into()], &|m| Some(if m == "S6" { "S" } else { "M" }.to_string()), &|p| p.to_string());
            assert!(text.contains("\n# M\nscreen:K1:60\n") && text.contains("\n# S\nscreen:S6:5\n"), "{text}");
            assert_eq!(text.matches("option:base_ring:0\n").count(), 1);
            let unlisted = c.to_text_by_panel(&[], &|m| Some(m.to_string()), &|p| p.to_string());
            assert!(unlisted.contains("\n# K1\nscreen:K1:60\n"), "a panel with nothing but its brightness: {unlisted}");
        }
        let (mut bad, unread) = SurfaceConfig::parse("screen:K1:4\nscreen:K1:101\nscreen:K1:x\noption:base_ring:101\noption:base_ring:x\noption:base_ring:-1\n");
        assert!(bad.screens.is_empty() && bad.base_ring.is_none() && unread.len() == 6, "{unread:?}");
        assert!(!bad.to_text().contains("base_ring"));
        for percent in [0, 1, 100] {
            bad.base_ring = Some(percent);
            assert_eq!(SurfaceConfig::parse(&bad.to_text()).0.base_ring, Some(percent));
        }
        for (set, kept) in [(0, 5), (200, 100), (70, 70)] {
            bad.set_screen_brightness("K1", set);
            assert_eq!((bad.screen_brightness("K1"), bad.screens.len()), (Some(kept), 1));
        }
    }

    /// Whether a module vibrates is kept by module, written with the lines of its own panel; a
    /// choice made again replaces the last, a module without a line has none, and anything but
    /// `on` or `off` is refused. Twice.
    #[test]
    fn a_panel_keeps_whether_it_vibrates() {
        let mut text = String::from("vibration:N4:on\nvibration:N5:off\n");
        for _ in 0..2 {
            let (c, unread) = SurfaceConfig::parse(&text);
            assert!(unread.is_empty(), "{unread:?}");
            assert_eq!((c.vibration("N4"), c.vibration("N5"), c.vibration("N6")), (Some(true), Some(false), None));
            text = c.to_text_by_panel(&["A".into(), "B".into()], &|m| Some(if m == "N4" { "A" } else { "B" }.to_string()), &|p| p.to_string());
            assert!(text.contains("\n# A\nvibration:N4:on\n") && text.contains("\n# B\nvibration:N5:off\n"), "{text}");
        }
        let (mut c, unread) = SurfaceConfig::parse("vibration:N4:yes\nvibration:N4\nvibration:N4:1\n");
        assert!(c.vibrations.is_empty() && unread.len() == 3, "{unread:?}");
        for on in [true, false, false, true] {
            c.set_vibration("N4", on);
            assert_eq!((c.vibration("N4"), c.vibrations.len()), (Some(on), 1));
            assert_eq!(SurfaceConfig::parse(&c.to_text()).0.vibration("N4"), Some(on));
        }
    }

    /// A layer renamed takes every line that names it, and the layers under it, along; the file
    /// reads back the same; a name another layer has, a bad name or an unknown layer is refused.
    #[test]
    fn a_renamed_layer_takes_every_line_along() {
        let (mut c, unread) = SurfaceConfig::parse(
            "option:layered_displays:1\nlayerkey:P1:key10:menu\nin:menu:layerkey:P1:key1:menu/RX2\n             swapkey:S6:button0:menu2:page\nin:menu:masterhub:P1:key3:nr_toggle\n             in:menu/RX2:masterhub:K1:knob0:vfo_b_tune\nin:menu/RX2:display:K1:knob0:P1:key6\n             in:menu/RX2:keep:P1:key4\nback:menu/RX2:P1:key0\nready:menu\nready:menu/RX2\n             in:menu:group:Vol:P1:key5\nmember:Vol:K1:knob1:P1:key6:vfo_a_volume\nin:menu:led:K1:knob1:5\n",
        );
        assert!(unread.is_empty(), "{unread:?}");
        let before = c.to_text();
        assert_eq!(c.rename_layer("menu", "radio", &all).as_deref(), Some("radio"));
        let text = c.to_text();
        assert!(!text.split(|ch: char| ch == ':' || ch == '/' || ch == '\n').any(|w| w == "menu"), "{text}");
        assert_eq!(text.lines().count(), before.lines().count(), "no line lost");
        assert_eq!(c.function_of("masterhub", "K1", "knob0", Some("radio/RX2")), Some(RadioFunction::VfoBTune));
        assert_eq!(c.function_of("masterhub", "P1", "key3", Some("radio")), Some(RadioFunction::NrToggle));
        assert!(c.is_ready(Some("radio/RX2"), &all));
        assert_eq!(c.back_key("radio/RX2", &all).map(|b| b.control.as_str()), Some("key0"));
        let (back, unread) = SurfaceConfig::parse(&text);
        assert!(unread.is_empty(), "{unread:?}");
        assert_eq!(back, c);
        // A layer under another keeps its place; a swap key's page is renamed in it.
        assert_eq!(c.rename_layer("radio/RX2", "B", &all).as_deref(), Some("radio/B"));
        assert_eq!(c.rename_layer("page", "page2", &all).as_deref(), Some("page2"));
        assert_eq!(c.slot("streonor", "S6", "button0", None), Some(Slot::Swap("menu2".into(), "page2".into())));
        // Refused.
        assert_eq!(c.rename_layer("radio", "menu2", &all), None, "another layer has it");
        assert_eq!(c.rename_layer("radio", "radio", &all), None, "its own name");
        assert_eq!(c.rename_layer("radio", "a b", &all), None, "a bad name");
        assert_eq!(c.rename_layer("none", "x", &all), None, "no such layer");
        let (mut d, unread) = SurfaceConfig::parse("option:layered_displays:1\nin:b/x:masterhub:P1:key3:nr_toggle\nlayerkey:P1:key10:a\n".replace("\n", "\n").as_str());
        assert!(unread.is_empty(), "{unread:?}");
        assert_eq!(d.rename_layer("a", "b", &all), None, "b has a layer under it already");
        assert_eq!(renamed("radio2", "radio", "x"), None, "a name that only starts the same did not move");
    }

    /// A swap key switches between its two pages, 1, 2, 1, 2, and from any other layer to its
    /// first; it is no way back, it stays what it is on its pages (also on a screen key), the
    /// file keeps it, and a panel starts on the first page of its first swap key.
    #[test]
    fn a_swap_key_goes_between_its_two_pages() {
        let none = GroupsOn::default();
        let (mut c, unread) = SurfaceConfig::parse(
            "option:layered_displays:1\nswapkey:S6:button0:P1:P2\nswapkey:S6:button1:P3:P4\nlayerkey:S6:key10:menu\n             in:P1:streonor:S6:key1:mode_lsb\nin:P2:streonor:S6:key1:mode_usb\n",
        );
        assert!(unread.is_empty(), "{unread:?}");
        let press = |c: &SurfaceConfig, control: &str, active: Option<&str>| c.act("streonor", "S6", control, Some(true), active, false, false, &none);
        // Twice round, without starting again.
        let mut active: Option<String> = None;
        for want in ["P1", "P2", "P1", "P2"] {
            match press(&c, "button0", active.as_deref()) {
                Act::Layer(next) => active = next,
                other => panic!("{other:?}"),
            }
            assert_eq!(active.as_deref(), Some(want));
            // A press on a panel is a press and a release: the release does nothing.
            assert_eq!(c.act("streonor", "S6", "button0", Some(false), active.as_deref(), false, false, &none), Act::Nothing, "{want}");
        }
        assert_eq!(press(&c, "button1", Some("P2")), Act::Layer(Some("P3".into())), "another key: its first page");
        assert_eq!(press(&c, "button1", Some("P3")), Act::Layer(Some("P4".into())));
        assert_eq!(press(&c, "button0", Some("P4")), Act::Layer(Some("P1".into())));
        assert_eq!(press(&c, "button0", Some("menu")), Act::Layer(Some("P1".into())), "from a plain layer");
        assert_eq!(press(&c, "button0", Some("P1/sub")), Act::Layer(Some("P2".into())), "from a layer under page 1");
        assert_eq!(c.function_of("streonor", "S6", "key1", Some("P2")), Some(RadioFunction::ModeUsb), "each page its own");
        // On its pages it stays a swap key: nothing else is learned on it there.
        assert_eq!(c.slot("streonor", "S6", "button0", Some("P2")), Some(Slot::Swap("P1".into(), "P2".into())));
        assert!(c.is_opener_on_chain("S6", "button0", Some("P2")));
        assert!(!c.set_in(Some("P2"), "streonor", "S6", "button0", RadioFunction::NrToggle), "refused on its page");
        // Also a screen key, which on a page is empty without a choice.
        assert!(c.set_swap_key("S6", "key6", "P5", "P6"));
        assert_eq!(c.slot("streonor", "S6", "key6", Some("P6")), Some(Slot::Swap("P5".into(), "P6".into())));
        // Both pages are layers of the panel of the key, opened by it.
        for page in ["P1", "P2", "P5", "P6"] {
            assert!(c.layers_of(&|m| m == "S6").contains(&page.to_string()), "{page}");
            assert_eq!(c.modules_in(page), ["S6"], "{page}");
        }
        // The file keeps it.
        let text = c.to_text();
        assert!(text.contains("swapkey:S6:button0:P1:P2\n"), "{text}");
        let (back, unread) = SurfaceConfig::parse(&text);
        assert!(unread.is_empty(), "{unread:?}");
        assert_eq!(back, c);
        // A panel starts on the first page of its first swap key; without one in the base.
        assert_eq!(c.start_layer(&|m| m == "S6").as_deref(), Some("P1"));
        assert_eq!(c.start_layer(&|m| m == "P1"), None);
        // The other order: a back key already on the control goes when it becomes a swap key,
        // and so does what its pages had on it; on page 1 a press goes to page 2.
        let (mut b, unread) = SurfaceConfig::parse(
            "option:layered_displays:1\nlayerkey:S6:button2:Q\nback:Q:S6:button4\nin:R:streonor:S6:button4:nr_toggle\n",
        );
        assert!(unread.is_empty(), "{unread:?}");
        assert!(b.set_swap_key("S6", "button4", "Q", "R"));
        assert!(b.back_key("Q", &all).is_none(), "the back key went");
        assert!(!b.to_text().contains("in:R:streonor:S6:button4"), "what page 2 had on it went");
        assert_eq!(b.act("streonor", "S6", "button4", Some(true), Some("Q"), false, false, &none), Act::Layer(Some("R".into())));
        let (again, unread) = SurfaceConfig::parse(&b.to_text());
        assert!(unread.is_empty(), "every line reads back: {unread:?}");
        assert_eq!(again, b);
        // A swap key is no back key, of its own page or another layer: page 2 would be lost.
        assert!(!c.set_back_key("P1", "S6", "button0"));
        assert!(!c.set_back_key("menu", "S6", "button0"));
        // Refused: a page that is no layer of the base, the same page twice.
        assert!(!c.set_swap_key("S6", "button2", "P1/sub", "P2"));
        assert!(!c.set_swap_key("S6", "button2", "P7", "P7"));
        // A key that becomes something else is a swap key no more.
        assert!(c.set_in(None, "streonor", "S6", "button1", RadioFunction::NrToggle));
        assert_eq!(c.slot("streonor", "S6", "button1", None), Some(Slot::Function(RadioFunction::NrToggle)));
    }

    /// One name is a layer on each panel that has it: what is done to it on one panel (ready,
    /// a back key, choosing again, renaming, removing) leaves the other's as it was, in either
    /// order and done twice; and the file reads back the same.
    #[test]
    fn one_name_is_a_layer_on_each_panel() {
        let text = "option:layered_displays:1\noption:keep_by_choice:1\n\
             masterhub:P1:key0:ptt\n\
             streonor:S6:key0:nr_toggle\n\
             n4pro:N4:key0:nr_toggle\n\
             layerkey:P1:key10:menu\n\
             layerkey:S6:button0:RX1\n\
             layerkey:N4:key9:RX1\n\
             in:RX1:streonor:S6:key1:mode_usb\n\
             in:RX1:n4pro:N4:key1:mode_lsb\n\
             in:RX1:keep:S6:key0\n\
             in:RX1:keep:N4:key0\n\
             in:RX1:layerkey:S6:key2:RX1/sub\n\
             in:RX1:layerkey:N4:key2:RX1/sub\n\
             in:RX1/sub:streonor:S6:key3:mode_am\n\
             in:RX1/sub:n4pro:N4:key3:mode_fm\n";
        let s6 = |m: &str| m == "S6";
        let n4 = |m: &str| m == "N4";
        let fresh = || {
            let (c, unread) = SurfaceConfig::parse(text);
            assert!(unread.is_empty(), "{unread:?}");
            c
        };
        let same_text = |c: &SurfaceConfig| {
            let (back, unread) = SurfaceConfig::parse(&c.to_text());
            assert!(unread.is_empty(), "{unread:?}");
            assert_eq!(&back, c, "read back the same");
        };
        let (s6_layers, n4_layers) = (vec!["RX1".to_string(), "RX1/sub".to_string()], vec!["RX1".to_string(), "RX1/sub".to_string()]);
        let c = fresh();
        assert_eq!((c.layers_of(&s6), c.layers_of(&n4)), (s6_layers.clone(), n4_layers.clone()));
        assert!(!c.layers_of(&|m| m == "P1").contains(&"RX1".to_string()), "the MasterHub has no RX1");
        assert_eq!(c.function_of("streonor", "S6", "key1", Some("RX1")), Some(RadioFunction::ModeUsb));
        assert_eq!(c.function_of("n4pro", "N4", "key1", Some("RX1")), Some(RadioFunction::ModeLsb));
        // Each panel's opener is its way back.
        assert_eq!(c.slot("streonor", "S6", "button0", Some("RX1")), Some(Slot::LayerKey("RX1".into())));
        assert_eq!(c.slot("n4pro", "N4", "key9", Some("RX1")), Some(Slot::LayerKey("RX1".into())));
        for (one, other, one_m, other_m) in [(&s6 as &dyn Fn(&str) -> bool, &n4 as &dyn Fn(&str) -> bool, "S6", "N4"), (&n4, &s6, "N4", "S6")] {
            for pass in 0..2 {
                // Ready on one panel only.
                let mut c = fresh();
                assert!(c.set_ready("RX1", one) && c.set_ready("RX1", one), "pass {pass}");
                assert!(c.is_ready(Some("RX1"), one) && !c.is_ready(Some("RX1"), other), "{one_m} pass {pass}");
                same_text(&c);
                // A back key on one panel: the other's opener stays its way back.
                let back = if one_m == "S6" { "key5" } else { "key6" };
                assert!(c.set_back_key("RX1", one_m, back), "pass {pass}");
                let (other_dev, other_opener) = if other_m == "S6" { ("streonor", "button0") } else { ("n4pro", "key9") };
                assert_eq!(c.slot(other_dev, other_m, other_opener, Some("RX1")), Some(Slot::LayerKey("RX1".into())), "{other_m} pass {pass}");
                assert!(c.back_key("RX1", other).is_none() && c.back_key("RX1", one).is_some(), "pass {pass}");
                // A back key on the other panel leaves the first one's.
                let other_back = if other_m == "S6" { "key5" } else { "key6" };
                assert!(c.set_back_key("RX1", other_m, other_back), "pass {pass}");
                assert_eq!(c.back_key("RX1", one).map(|b| b.control.as_str()), Some(back), "pass {pass}");
                same_text(&c);
                c.remove_back_key("RX1", one);
                assert!(c.back_key("RX1", one).is_none() && c.back_key("RX1", other).is_some(), "pass {pass}");
                // Choosing again on one panel: the other keeps its choices and its ready.
                assert!(c.set_ready("RX1", other));
                c.reset_layer("RX1", one);
                assert!(!c.is_ready(Some("RX1"), one) && c.is_ready(Some("RX1"), other), "pass {pass}");
                assert!(c.decisions.iter().any(|d| d.layer == "RX1" && d.module == other_m), "pass {pass}");
                assert!(!c.decisions.iter().any(|d| d.layer == "RX1" && d.module == one_m), "pass {pass}");
                // Renamed on one panel: the other's RX1 stays, with all under it.
                let before_other: Vec<String> = c.to_text().lines().filter(|l| l.contains(other_m)).map(str::to_string).collect();
                assert_eq!(c.rename_layer("RX1", "RX9", one).as_deref(), Some("RX9"), "pass {pass}");
                assert_eq!(c.layers_of(one), ["RX9", "RX9/sub"], "pass {pass}");
                assert_eq!(c.layers_of(other), ["RX1", "RX1/sub"], "pass {pass}");
                let after_other: Vec<String> = c.to_text().lines().filter(|l| l.contains(other_m)).map(str::to_string).collect();
                assert_eq!(after_other, before_other, "{other_m} untouched, pass {pass}");
                // Back to the name the other panel has: allowed, it is another panel's.
                assert_eq!(c.rename_layer("RX9", "RX1", one).as_deref(), Some("RX1"), "pass {pass}");
                same_text(&c);
                // Removed on one panel: the other keeps its layer and what is in it.
                assert!(c.remove_layer("RX1", one), "pass {pass}");
                assert!(c.layers_of(one).is_empty(), "pass {pass}");
                assert_eq!(c.layers_of(other), ["RX1", "RX1/sub"], "pass {pass}");
                let after_other: Vec<String> = c.to_text().lines().filter(|l| l.contains(other_m)).map(str::to_string).collect();
                assert_eq!(after_other, before_other, "{other_m} untouched by the removal, pass {pass}");
                assert!(!c.remove_layer("RX1", one), "nothing left of it, pass {pass}");
                same_text(&c);
            }
        }
        // A `ready` of before layers per panel holds for each panel whose key opens the layer; one
        // for a layer that nothing else names goes, and it is on no panel's tab.
        let (old, unread) = SurfaceConfig::parse(&format!("{text}ready:RX1\nready:gone\n"));
        assert!(unread.is_empty(), "{unread:?}");
        assert!(old.is_ready(Some("RX1"), &s6) && old.is_ready(Some("RX1"), &n4));
        assert!(!old.is_ready(Some("gone"), &s6) && !old.is_ready(Some("gone"), &n4), "a layer nothing names");
        assert!(!old.to_text().contains("ready:gone") && !old.layers_of(&s6).contains(&"gone".to_string()));
        assert!(old.to_text().contains("ready:RX1:S6\n") && old.to_text().contains("ready:RX1:N4\n"));
        same_text(&old);
        // A module whose lines do not say its panel counts as of the panel for a back key, as one
        // name was one layer before.
        let (mut u, _) = SurfaceConfig::parse("option:layered_displays:1\noption:keep_by_choice:1\nlayerkey:U9:key1:menu\nlayerkey:P1:key10:menu\nmasterhub:P1:key0:ptt\n");
        assert!(u.set_back_key("menu", "P1", "key5"));
        assert_eq!(u.slot("masterhub", "U9", "key1", Some("menu")), None, "U9's opener is replaced too");
        // A group stays of one panel: its key on the MasterHub refuses one on the S6.
        let (g, unread) = SurfaceConfig::parse("option:layered_displays:1\ngroup:Vol:P1:key5\nmember:Vol:K1:knob0:P1:key6:vfo_a_volume\n");
        assert!(unread.is_empty(), "{unread:?}");
        let panel_of = |m: &str| match m {
            "P1" => Some("masterhub".to_string()),
            "S6" => Some("streonor:S6".to_string()),
            _ => None,
        };
        assert!(g.group_of_other_panel("Vol", "streonor:S6", &panel_of), "Vol's key is on the MasterHub");
        assert!(!g.group_of_other_panel("Vol", "masterhub", &panel_of));
        assert!(!g.group_of_other_panel("New", "streonor:S6", &panel_of));
    }

    /// Saved per panel, each panel's lines together under its heading; read back it is the same,
    /// the `ready` of a layer no key opens included (of the panel of the module with lines in it).
    #[test]
    fn the_file_keeps_each_panel_together() {
        let (c, _) = SurfaceConfig::parse(
            "option:layered_displays:1\n\
             in:PA:empty:P1:key3\n\
             ready:PA\n\
             streonor:S6:key0:nr_toggle\n\
             masterhub:P1:key0:ptt\n\
             layerkey:S6:button0:six\n\
             layerkey:P1:key10:menu\n\
             in:six:streonor:S6:key1:mode_usb\n\
             ready:six\n\
             ready:menu\n\
             led:K1:knob0:20\n",
        );
        let panel_of = |m: &str| match m {
            "P1" | "K1" => Some("masterhub".to_string()),
            "S6" => Some("streonor:S6".to_string()),
            _ => None,
        };
        let text = c.to_text_by_panel(&["masterhub".to_string(), "streonor:S6".to_string()], &panel_of, &|p| p.to_uppercase());
        let mh = text.find("# MASTERHUB").unwrap();
        let s6 = text.find("# STREONOR:S6").unwrap();
        assert!(mh < s6);
        for line in ["masterhub:P1:key0:ptt", "layerkey:P1:key10:menu", "ready:menu", "led:K1:knob0:20"] {
            let at = text.find(line).unwrap();
            assert!(mh < at && at < s6, "{line}");
        }
        for line in ["streonor:S6:key0:nr_toggle", "in:six:streonor:S6:key1:mode_usb", "ready:six"] {
            assert!(text.find(line).unwrap() > s6, "{line}");
        }
        assert_eq!(text.matches("ready:PA:P1\n").count(), 1, "a layer no key opens keeps its ready, once");
        assert!(text.find("ready:PA:P1").unwrap() < s6, "with the MasterHub, whose lines are in it");
        let (back, unread) = SurfaceConfig::parse(&text);
        assert!(unread.is_empty(), "{unread:?}");
        let lines = |t: &str| t.lines().filter(|l| !l.starts_with('#') && !l.is_empty()).map(String::from).collect::<std::collections::BTreeSet<_>>();
        assert_eq!(lines(&back.to_text()), lines(&c.to_text()), "the same lines");
        let again = back.to_text_by_panel(&["masterhub".to_string(), "streonor:S6".to_string()], &panel_of, &|p| p.to_uppercase());
        assert_eq!(again, text, "saved twice, the same file");
    }

    fn stays_now(c: &SurfaceConfig, screen: &str) -> bool {
        c.stays_in_sight("masterhub", "P1", screen, None)
    }

    /// Only a numbered knob, fader or roller and the dial turn; nothing else that looks like one.
    #[test]
    fn only_a_named_control_turns() {
        for name in ["knob0", "knob12", "fader4", "roller1", "dial"] {
            assert!(turns(name), "{name}");
        }
        for name in ["knob", "knobpress1", "dial1", "dialpress", "knob1a", "Knob1", "key3", "fader", "", "rollerx"] {
            assert!(!turns(name), "{name}");
        }
    }

    /// A group key, a layer key, a PTT key and a TUNE key stay in sight while something shown there
    /// moves; a member's screen, an empty key and one with a tune that ends by itself do not; on the
    /// dial its press counts.
    #[test]
    fn a_group_layer_or_ptt_key_stays_in_sight() {
        let mut c = groups();
        c.set("masterhub", "P1", "key0", RadioFunction::Ptt);
        assert!(c.set_layer_key(None, "D1", "dialpress", "Tune"));
        let stays = |s: &str| c.stays_in_sight("masterhub", "P1", s, None);
        assert!(stays("key2") && stays("key11") && stays("key0"), "group, layer, PTT");
        assert!(!stays("key4") && !stays("key13"), "a member's screen, an empty key");
        assert!(c.stays_in_sight("masterhub", "D1", "dial", None), "the dial whose press is a layer key");
        assert!(c.set_in(Some("Audio"), "masterhub", "P1", "key13", RadioFunction::YaesuPtt));
        assert!(c.stays_in_sight("masterhub", "P1", "key13", Some("Audio")) && !stays_now(&c, "key13"), "the active layer's");
        c.set("masterhub", "P1", "key9", RadioFunction::TuneToggle);
        c.set("masterhub", "P1", "key10", RadioFunction::TunerTune);
        assert!(c.stays_in_sight("masterhub", "P1", "key9", None), "the TUNE");
        assert!(!c.stays_in_sight("masterhub", "P1", "key10", None), "a tune that ends by itself");
    }

    /// The TUNE of Thetis is no member's screen either, whichever comes first and in whichever
    /// layer: a press there is swallowed while the group is on, and the TUNE only goes off with a
    /// press. A member is refused on a TUNE key, the TUNE on a member's screen (the dial's press
    /// too), and a file with both keeps the TUNE and says the member line. Twice.
    #[test]
    fn a_tune_key_never_shows_a_member() {
        let mut c = groups();
        for pass in 0..2 {
            assert!(c.set_in(Some("Audio"), "masterhub", "P1", "key13", RadioFunction::TuneToggle), "pass {pass}");
            assert!(!c.add_member("Volume", "K1", "knob0", "P1", "key13", RadioFunction::Drive), "pass {pass}: a TUNE in another layer");
            assert!(c.add_member("Volume", "K1", "knob0", "P1", "key12", RadioFunction::Drive), "pass {pass}");
            assert!(c.add_member("Volume", "K1", "knob1", "D1", "dial", RadioFunction::Drive), "pass {pass}");
            for layer in [None, Some("Audio")] {
                assert!(!c.set_in(layer, "masterhub", "P1", "key12", RadioFunction::TuneToggle), "pass {pass}: {layer:?}");
                assert!(!c.set_in(layer, "masterhub", "D1", "dialpress", RadioFunction::TuneToggle), "pass {pass}: the dial's press, {layer:?}");
            }
            assert!(c.set_in(None, "masterhub", "P1", "key12", RadioFunction::TunerTune), "pass {pass}: a tune that ends by itself is fine");
            let (read, unread) = SurfaceConfig::parse("masterhub:P1:key12:tune_toggle\ngroup:Volume:P1:key2\nmember:Volume:K1:knob2:P1:key12:drive\n");
            assert_eq!(unread, vec!["member:Volume:K1:knob2:P1:key12:drive".to_string()], "pass {pass}");
            assert_eq!(read.mappings.len(), 1, "pass {pass}: the TUNE is read");
        }
    }

    /// A press on a place of a swipe list goes on its zone; on the knob's press only while no
    /// carousel's knob goes with the list (the knob's press is then the carousel's switch, or with
    /// a key of its own for the switch, the knob's).
    /// One there already is said, with whether its zone can take it, and moves there. A knob that
    /// keeps its place takes nothing. Twice on one file.
    #[test]
    fn a_press_on_a_place_goes_where_it_lives() {
        let text = "carousel:n4pro:N4:knob3:off:A,B\nready:A\nready:B\nn4pro:N4:knobpress11:nr_toggle\nn4pro:N4:knobpress12:anf_toggle\nn4pro:N4:strip12:rx1_meter\n";
        let (mut c, unread) = SurfaceConfig::parse(text);
        assert!(unread.is_empty(), "{unread:?}");
        for pass in 0..2 {
            assert_eq!(c.carousel_knob_swipes("N4", None), Some(3), "pass {pass}: off, it goes with the list");
            assert!(!c.press_fits_on_the_knob("N4", None), "pass {pass}");
            assert_eq!(c.presses_under_the_carousel("N4", None), [(11, true), (12, false)], "pass {pass}: the zone of 12 is taken");
            let mut tried = c.clone();
            assert_eq!(tried.put_on_place(None, "N4", 13, RadioFunction::NbToggle, true), None, "pass {pass}: not on the knob");
            assert_eq!(tried.put_on_place(None, "N4", 13, RadioFunction::NbToggle, false).as_deref(), Some("strip13"), "pass {pass}: on its zone");
            assert_eq!(tried.add_place(None, "N4", RadioFunction::NbToggle, true), None, "pass {pass}: a new one neither");
            assert!(!c.clone().press_to_the_strip("N4", None, 12), "pass {pass}: its zone is taken");
            assert!(!c.clone().press_to_the_strip("N4", None, 13), "pass {pass}: no press there");
            let mut moved = c.clone();
            assert!(moved.press_to_the_strip("N4", None, 11), "pass {pass}");
            let of = |c: &SurfaceConfig, control: &str| c.function_of(crate::n4pro::DEVICE, "N4", control, None);
            assert_eq!((of(&moved, "strip11"), of(&moved, "knobpress11")), (Some(RadioFunction::NrToggle), None), "pass {pass}");
            assert_eq!(moved.presses_under_the_carousel("N4", None), [(12, false)], "pass {pass}");
            // On, the carousel's knob keeps its place: it takes nothing, and the others swipe.
            let mut on = c.clone();
            assert!(on.switch_carousel("N4"));
            assert_eq!(on.put_on_place(None, "N4", 3, RadioFunction::Drive, false), None, "pass {pass}: knob 4 keeps its place");
            assert_eq!(on.put_on_place(None, "N4", 2, RadioFunction::Drive, false).as_deref(), Some("knob2"), "pass {pass}: knob 3 is a place");
            assert_eq!(on.carousel_knob_swipes("N4", None), Some(3), "pass {pass}: whatever it is now");
            // Without a carousel a press may go on the knob.
            let mut none = c.clone();
            assert!(none.remove_carousel("N4"));
            assert_eq!(none.presses_under_the_carousel("N4", None), [], "pass {pass}");
            assert_eq!(none.add_place(None, "N4", RadioFunction::NbToggle, true).as_deref(), Some("knobpress13"), "pass {pass}");
            assert_eq!(none.add_place(None, "N4", RadioFunction::Ptt, false), None, "pass {pass}: a PTT never, its zone tells no release");
            // A carousel there whose knob keeps its place goes not with the list: a press may go
            // on the knob.
            let (kept, unread) = SurfaceConfig::parse(&format!("{text}layerkey:N4:strip3:A\n"));
            assert!(unread.is_empty(), "{unread:?}");
            assert_eq!(kept.carousel_knob_swipes("N4", None), None, "pass {pass}: its knob keeps its place");
            assert!(kept.press_fits_on_the_knob("N4", None), "pass {pass}");
            assert_eq!(kept.clone().put_on_place(None, "N4", 13, RadioFunction::NbToggle, true).as_deref(), Some("knobpress13"), "pass {pass}");
            // A carousel shows on a key only, never on a part of a knob.
            assert_eq!(SurfaceConfig::parse(&text.replace("knob3:off:A,B", "knob3:off:A,B:show:N4:strip3")).1.len(), 1, "pass {pass}");
            // On, with no screen chosen it shows on the zone of its knob, and a layer key there keeps
            // its place still, as when it is off. Off, a layer key on its knob keeps it as well.
            for (state, at) in [("on", "strip3"), ("off", "knob3")] {
                let (kept, unread) = SurfaceConfig::parse(&format!("{}layerkey:N4:{at}:A\n", text.replace("knob3:off:A,B", &format!("knob3:{state}:A,B"))));
                assert!(unread.is_empty(), "{unread:?}");
                assert_eq!(kept.carousel_knob_swipes("N4", None), None, "pass {pass}: {state}, a layer key on {at}");
            }
            // A zone the file refuses the press on: a member's screen, with a TUNE.
            let (mut member, unread) = SurfaceConfig::parse(&format!("{text}n4pro:N4:knobpress13:tune_toggle\n"));
            assert!(unread.is_empty(), "{unread:?}");
            assert!(member.set_group(None, "G", "N4", "key0"));
            assert!(member.add_member("G", "N4", "knob0", "N4", "strip13", RadioFunction::Drive));
            assert!(member.zone_is_free("N4", 13, None), "pass {pass}: free, but the file refuses it");
            assert!(!member.press_to_the_strip("N4", None, 13), "pass {pass}: no TUNE on a member's screen");
            assert_eq!(member.function_of(crate::n4pro::DEVICE, "N4", "knobpress13", None), Some(RadioFunction::TuneToggle), "pass {pass}: it stays");
            c = SurfaceConfig::parse(&c.to_text()).0;
        }
    }

    /// A zone that shows a knob's value is not free: no press is put there, none moved there, and
    /// the wizard is told so; the value stays in sight. Also after the file is written and read.
    #[test]
    fn a_zone_showing_a_knob_s_value_is_not_free() {
        let text = "carousel:n4pro:N4:knob3:off:A,B\nready:A\nready:B\nn4pro:N4:knobpress11:nr_toggle\nn4pro:N4:knob11:drive\nn4pro:N4:knobpress12:anf_toggle\n";
        let (mut c, unread) = SurfaceConfig::parse(text);
        assert!(unread.is_empty(), "{unread:?}");
        c.show_on_its_strip(None, "N4", "knob11");
        for pass in 0..2 {
            assert!(!c.zone_is_free("N4", 11, None), "pass {pass}: the value of knob 12 shows there");
            assert!(c.zone_is_free("N4", 12, None), "pass {pass}");
            assert!(c.zone_is_free("N5", 11, None), "pass {pass}: zone 12 of another N4 Pro is free");
            // The carousel's own place is never among the dead presses. Switched by its knob's press,
            // the file takes no function there; switched by a key of its own, the press keeps its
            // function on the knob and is left out of the list as well (`n != its_place`).
            let mut own = c.clone();
            assert!(!own.set_in(None, crate::n4pro::DEVICE, "N4", "knobpress3", RadioFunction::NbToggle), "pass {pass}");
            assert_eq!(own.presses_under_the_carousel("N4", None), [(11, false), (12, true)], "pass {pass}: not place 4");
            let (mut keyed, unread) = SurfaceConfig::parse(&text.replace("knob3:off:A,B\n", "knob3:off:A,B:switch:P1:key9\nn4pro:N4:knobpress3:nb_toggle\n"));
            assert!(unread.is_empty(), "pass {pass}: {unread:?}");
            keyed.show_on_its_strip(None, "N4", "knob11");
            assert!(matches!(keyed.slot(crate::n4pro::DEVICE, "N4", "knobpress3", None), Some(Slot::Function(RadioFunction::NbToggle))), "pass {pass}: a function on the knob's press");
            assert_eq!(keyed.presses_under_the_carousel("N4", None), [(11, false), (12, true)], "pass {pass}: and still not place 4");
            assert_eq!(c.presses_under_the_carousel("N4", None), [(11, false), (12, true)], "pass {pass}");
            assert!(!c.clone().press_to_the_strip("N4", None, 11), "pass {pass}: not onto the value");
            assert_eq!(c.clone().put_on_place(None, "N4", 11, RadioFunction::NbToggle, false), None, "pass {pass}");
            let mut moved = c.clone();
            assert!(moved.press_to_the_strip("N4", None, 12), "pass {pass}");
            assert_eq!(moved.display_in("N4", "knob11", None).map(|d| d.screen.clone()).as_deref(), Some("strip11"), "pass {pass}: still in sight");
            c = SurfaceConfig::parse(&c.to_text()).0;
        }
        // A link of a layer, as a file may have it: in that layer only.
        let layered = "in:X:n4pro:N4:knob14:tune_drive\nin:X:n4pro:N4:knobpress14:tune_toggle\nin:X:display:N4:knob14:N4:strip14\nready:X\n";
        let (with, unread) = SurfaceConfig::parse(layered);
        assert!(unread.is_empty(), "{unread:?}");
        let (without, _) = SurfaceConfig::parse(&layered.replace("in:X:display:N4:knob14:N4:strip14\n", ""));
        for pass in 0..2 {
            assert!(!with.zone_is_free("N4", 14, Some("X")), "pass {pass}: Tune Drive shows there in X");
            assert!(with.zone_is_free("N4", 14, None), "pass {pass}: not in the base");
            assert!(without.zone_is_free("N4", 14, Some("X")), "pass {pass}: free without the link");
            assert_eq!(with.clone().put_on_place(Some("X"), "N4", 14, RadioFunction::NbToggle, false), None, "pass {pass}");
            assert!(without.clone().put_on_place(Some("X"), "N4", 14, RadioFunction::NbToggle, false).is_some(), "pass {pass}: put there without the link");
        }
    }

    /// A member shows on a screen and nowhere else: one on a knob's press or on the dial's press is
    /// refused, also in a file, so no question about a member's screen asks a control that is none.
    /// The press of a member's screen is swallowed while its group is on, the dial's too.
    #[test]
    fn a_member_is_on_a_screen() {
        let mut c = groups();
        for pass in 0..2 {
            for screen in ["knobpress0", "dialpress", "knob1"] {
                assert!(!c.add_member("Volume", "K1", "knob1", "K1", screen, RadioFunction::Drive), "pass {pass}: {screen}");
            }
            let (read, unread) = SurfaceConfig::parse("group:G:P1:key1\nmember:G:K1:knob1:K1:knobpress0:drive\n");
            assert_eq!(unread, vec!["member:G:K1:knob1:K1:knobpress0:drive".to_string()], "pass {pass}");
            assert!(read.groups[0].members.is_empty(), "pass {pass}");
            assert!(c.add_member("Volume", "K1", "knob1", "D1", "dial", RadioFunction::Drive), "pass {pass}");
            assert!(c.set_in(None, "masterhub", "D1", "dialpress", RadioFunction::BandUp), "pass {pass}");
            let mut on = GroupsOn::default();
            assert_eq!(c.act("masterhub", "D1", "dialpress", Some(true), None, false, false, &on), Act::Run(RadioFunction::BandUp), "pass {pass}: off");
            on.toggle(&c, "Volume");
            assert_eq!(c.act("masterhub", "D1", "dialpress", Some(true), None, false, false, &on), Act::Nothing, "pass {pass}: the dial's press is its screen's");
            assert_eq!(c.act("masterhub", "D1", "dialpress", Some(false), None, false, false, &on), Act::Run(RadioFunction::BandUp), "pass {pass}: a release goes on");
            assert!(!c.set_in(None, "masterhub", "D1", "dialpress", RadioFunction::TuneToggle), "pass {pass}");
        }
    }

    /// A PTT key never shows a member, whichever comes first and in whichever layer the PTT is:
    /// a member is refused on it, a PTT is refused on a member's screen (the dial's press too),
    /// and an old file with both keeps the PTT and says the member line.
    #[test]
    fn a_ptt_key_never_shows_a_member() {
        let mut c = groups();
        assert!(c.set_in(Some("Audio"), "masterhub", "P1", "key13", RadioFunction::YaesuPtt));
        assert!(!c.add_member("Volume", "K1", "knob0", "P1", "key13", RadioFunction::Drive), "a PTT in another layer");
        assert!(c.add_member("Volume", "K1", "knob0", "P1", "key12", RadioFunction::Drive));
        assert!(c.add_member("Volume", "K1", "knob1", "D1", "dial", RadioFunction::Drive));
        assert!(!c.set_in(None, "masterhub", "P1", "key12", RadioFunction::Ptt));
        assert!(!c.set_in(Some("Audio"), "masterhub", "P1", "key12", RadioFunction::Radio2Ptt));
        assert!(!c.set_in(None, "masterhub", "D1", "dialpress", RadioFunction::Ptt), "the dial's press");
        // A knob press of the N4 Pro reports no release: no PTT of any radio there, in the base or
        // a layer, by hand or from the file; a key of it can, and so can the S6's knob press.
        for press in ["knobpress0", "knobpress1", "knobpress2", "knobpress3", "strip0", "strip1", "strip2", "strip3"] {
            for f in [RadioFunction::Ptt, RadioFunction::YaesuPtt, RadioFunction::Radio2Ptt] {
                for layer in [None, Some("Audio")] {
                    assert!(!c.set_in(layer, "n4pro", "N4", press, f), "{press} {f:?} {layer:?}");
                    assert!(c.set_in(layer, crate::streonor::DEVICE, "S6", press, f), "the S6: {press} {f:?} {layer:?}");
                }
                let key = f.config_key();
                let text = format!("n4pro:N4:{press}:{key}\nin:Audio:n4pro:N4:{press}:{key}\nn4pro:N4:key3:{key}\n");
                let (read, unread) = SurfaceConfig::parse(&text);
                assert_eq!(unread, vec![format!("n4pro:N4:{press}:{key}"), format!("in:Audio:n4pro:N4:{press}:{key}")], "{press} {f:?}");
                assert_eq!(read.mappings.len(), 1, "the key's line is read");
            }
            assert!(c.set_in(None, "n4pro", "N4", press, RadioFunction::BandUp), "another function there");
        }
        for f in [RadioFunction::Ptt, RadioFunction::YaesuPtt, RadioFunction::Radio2Ptt] {
            assert!(c.set_in(None, "n4pro", "N4", "key3", f), "{f:?}");
        }
        let mut d = groups();
        assert!(d.set_in(Some("Audio"), "masterhub", "D1", "dialpress", RadioFunction::Ptt));
        assert!(!d.add_member("Volume", "K1", "knob0", "D1", "dial", RadioFunction::Drive), "the PTT on the dial's press first");
        assert!(c.set_in(None, "masterhub", "P1", "key12", RadioFunction::NrToggle), "another function is fine");
        let old = "masterhub:P1:key12:ptt
group:Volume:P1:key2
member:Volume:K1:knob2:P1:key12:drive
";
        let (read, unread) = SurfaceConfig::parse(old);
        assert_eq!(unread, ["member:Volume:K1:knob2:P1:key12:drive"]);
        assert_eq!(read.slot("masterhub", "P1", "key12", None), Some(Slot::Function(RadioFunction::Ptt)));
    }

    /// A key on the way back that is (by hand) also a member's screen still goes back while the
    /// group is on; a knob shown on a screen only after its layer was set up has its press empty
    /// there too, as its turn.
    #[test]
    fn the_way_back_and_a_late_screen() {
        let mut c = tree();
        assert!(c.set_group(None, "Volume", "P1", "key2"));
        assert!(c.add_member("Volume", "K1", "knob0", "P1", "key6", RadioFunction::VfoAVolume));
        c.groups[0].members.push(Member {
            knob_module: "K1".into(),
            knob: "knob1".into(),
            screen_module: "P1".into(),
            screen: "key1".into(),
            function: RadioFunction::Drive,
        });
        let mut on = GroupsOn::default();
        on.toggle(&c, "Volume");
        c.decide("Audio", "P1", "key2", true);
        assert!(c.member_on_screen("masterhub", "P1", "key1", Some("Audio"), &on).is_some(), "the group works in Audio");
        assert_eq!(c.act("masterhub", "P1", "key1", Some(true), Some("Audio"), false, false, &on), Act::Layer(None));
        let mut d = SurfaceConfig::default();
        d.set("masterhub", "K1", "knob1", RadioFunction::RotorTarget);
        d.set("masterhub", "K1", "knobpress1", RadioFunction::RotorGo);
        assert!(d.set_layer_key(None, "P1", "key10", "menu"));
        d.set_ready("menu", &all);
        assert_eq!(d.function_of("masterhub", "K1", "knobpress1", Some("menu")), None, "not kept: empty, with its knob");
        d.decide("menu", "K1", "knob1", true);
        assert_eq!(d.function_of("masterhub", "K1", "knobpress1", Some("menu")), Some(RadioFunction::RotorGo), "its knob kept: so is the press");
        assert!(d.set_display(None, "K1", "knob1", "P1", "key14"));
        assert_eq!(d.function_of("masterhub", "K1", "knobpress1", Some("menu")), Some(RadioFunction::RotorGo), "a screen chosen later changes no layer");
        assert_eq!(d.function_of("masterhub", "K1", "knob1", Some("menu")), Some(RadioFunction::RotorTarget));
    }

    /// A file from before: its `display` lines were for every layer, and a control shown on a
    /// screen took that screen's choice in a layer, or was empty there. Read now, every control
    /// does in every layer what it did, the screens are the base's, and it saves as the new form.
    #[test]
    fn an_old_file_keeps_what_every_control_does() {
        let old = "masterhub:K1:knob0:vfo_a_volume\n\
                   masterhub:K1:knob1:vfo_b_volume\n\
                   masterhub:K1:knob2:rotor_target\n\
                   masterhub:K1:knobpress2:rotor_go\n\
                   layerkey:P1:key10:menu\n\
                   in:menu:keep:P1:key4\n\
                   in:menu:empty:P1:key5\n\
                   ready:menu\n\
                   in:menu/RX1:masterhub:K1:knob0:rit_offset\n\
                   ready:menu/RX1\n\
                   display:K1:knob0:P1:key4\n\
                   display:K1:knob1:P1:key5\n\
                   display:K1:knob2:P1:key10\n";
        let (c, unread) = SurfaceConfig::parse(old);
        assert!(unread.is_empty(), "{unread:?}");
        let f = |k: &str, l: Option<&str>| c.function_of("masterhub", "K1", k, l);
        // menu: knob0 on the kept key4, knob1 on the emptied key5, knob2 on the key that opens it.
        assert_eq!(f("knob0", Some("menu")), Some(RadioFunction::VfoAVolume));
        assert_eq!(f("knob1", Some("menu")), None);
        assert_eq!(f("knob2", Some("menu")), Some(RadioFunction::RotorTarget));
        assert_eq!(f("knobpress2", Some("menu")), Some(RadioFunction::RotorGo));
        // menu/RX1 has no choice of its own: knob0 has its own, knob1 (key5) was empty there,
        // knob2 is shown on the key that opens menu, on the way, so it was kept.
        assert_eq!(f("knob0", Some("menu/RX1")), Some(RadioFunction::RitOffset));
        assert_eq!(f("knob1", Some("menu/RX1")), None);
        assert_eq!(f("knob2", Some("menu/RX1")), Some(RadioFunction::RotorTarget));
        assert!(c.displays.iter().all(|d| d.layer.is_none()), "the screens are the base's");
        let text = c.to_text();
        assert!(text.contains("option:layered_displays:1"));
        let (again, unread) = SurfaceConfig::parse(&text);
        assert!(unread.is_empty(), "{unread:?}");
        assert_eq!(again.to_text(), text, "read and saved twice, the same");
        for k in ["knob0", "knob1", "knob2", "knobpress2"] {
            for l in [None, Some("menu"), Some("menu/RX1")] {
                assert_eq!(again.function_of("masterhub", "K1", k, l), f(k, l), "{k} {l:?}");
            }
        }
    }

    /// A back key chosen for a layer is its way back, there and below; the key that opened it is
    /// an ordinary key there (empty until something is learned on it), and still opens it above.
    #[test]
    fn a_layer_goes_back_with_its_chosen_key() {
        let (mut c, unread) = SurfaceConfig::parse(
            "option:layered_displays:1\n\
             layerkey:P1:key10:menu\n\
             in:menu:layerkey:P1:key1:menu/RX2\n\
             in:menu/RX2:layerkey:P1:key5:menu/RX2/sub\n\
             ready:menu\n\
             ready:menu/RX2\n",
        );
        assert!(unread.is_empty(), "{unread:?}");
        let rx2 = Some("menu/RX2");
        assert_eq!(c.slot("masterhub", "P1", "key1", rx2), Some(Slot::LayerKey("menu/RX2".into())), "before: the opener");
        assert!(!c.set_back_key("menu/RX2", "P1", "key10"), "the way back of menu, above");
        assert!(c.set_back_key("menu/RX2", "P1", "key0"));
        assert_eq!(c.slot("masterhub", "P1", "key0", rx2), Some(Slot::LayerKey("menu/RX2".into())), "the way back now");
        assert_eq!(c.act("masterhub", "P1", "key0", Some(true), rx2, false, false, &GroupsOn::default()), Act::Layer(Some("menu".into())));
        assert_eq!(c.slot("masterhub", "P1", "key1", rx2), None, "the opener is free there");
        assert!(c.set_in(rx2, "masterhub", "P1", "key1", RadioFunction::Rx2NrToggle), "and can be learned");
        assert_eq!(c.function_of("masterhub", "P1", "key1", rx2), Some(RadioFunction::Rx2NrToggle));
        assert_eq!(c.slot("masterhub", "P1", "key1", Some("menu")), Some(Slot::LayerKey("menu/RX2".into())), "it still opens RX2");
        assert_eq!(c.slot("masterhub", "P1", "key0", Some("menu/RX2/sub")), Some(Slot::LayerKey("menu/RX2".into())), "below too");
        assert_eq!(c.slot("masterhub", "P1", "key10", rx2), Some(Slot::LayerKey("menu".into())), "menu's way back stays");
        let (back, unread) = SurfaceConfig::parse(&c.to_text());
        assert!(unread.is_empty(), "{unread:?}");
        assert_eq!(back.to_text(), c.to_text());
        assert_eq!(back.back_key("menu/RX2", &all).map(|b| b.control.as_str()), Some("key0"), "the back key is saved and read");
        assert!(!c.set_back_key("menu/RX2", "P1", "key5"), "key5 opens the layer under RX2");
        assert!(!c.set_back_key("menu", "P1", "key5"), "key5 opens a layer two below menu");
        // One key, one way back on a chain: the layer below first, then the one above, is refused
        // as the other way round is.
        assert!(!c.set_back_key("menu/RX2/sub", "P1", "key0"), "RX2 above goes back with key0");
        let mut d = c.clone();
        d.remove_back_key("menu/RX2", &all);
        assert!(d.set_back_key("menu/RX2/sub", "P1", "key7"));
        assert!(!d.set_back_key("menu/RX2", "P1", "key7"), "the layer below goes back with key7");
        c.remove_back_key("menu/RX2", &all);
        assert_eq!(c.slot("masterhub", "P1", "key1", rx2), Some(Slot::LayerKey("menu/RX2".into())), "the opener again");
        assert!(!c.mappings.iter().any(|m| m.control == "key1" && m.layer.as_deref() == rx2), "what was learned on it goes");
    }

    /// The rule of build 42 for an old file (displays for every layer, a shown control taking the
    /// choice of its screen), kept here as the reference the conversion is held to.
    fn old_slot(c: &SurfaceConfig, module: &str, control: &str, active: Option<&str>) -> Option<Slot> {
        for l in chain(active) {
            if c.layer_keys.iter().any(|k| k.target == l && k.module == module && k.control == control) {
                return Some(Slot::LayerKey(l.to_string()));
            }
        }
        old_slot_in(c, module, control, active)
    }

    fn old_display_of<'a>(c: &'a SurfaceConfig, module: &str, control: &str) -> Option<&'a Display> {
        c.displays.iter().find(|d| d.module == module && d.control == control)
    }

    fn old_decision(c: &SurfaceConfig, layer: &str, module: &str, control: &str) -> Option<bool> {
        let own = |module: &str, control: &str| c.decisions.iter().find(|d| d.layer == layer && d.module == module && d.control == control).map(|d| d.keep);
        own(module, control).or_else(|| {
            let d = old_display_of(c, module, control)?;
            let on_screen = controls_of_screen(&d.screen);
            let opener = |m: &str, ctl: &str| chain(Some(layer)).iter().any(|l| c.layer_keys.iter().any(|k| k.target == *l && k.module == m && k.control == ctl));
            if on_screen.iter().any(|s| opener(&d.screen_module, s)) {
                Some(true)
            } else {
                own(&d.screen_module, &d.screen)
            }
        })
    }

    fn old_slot_in(c: &SurfaceConfig, module: &str, control: &str, layer: Option<&str>) -> Option<Slot> {
        if let Some(k) = c.layer_keys.iter().find(|k| k.within.as_deref() == layer && k.module == module && k.control == control) {
            return Some(Slot::LayerKey(k.target.clone()));
        }
        if let Some(m) = c.mappings.iter().find(|m| m.module == module && m.control == control && m.layer.as_deref() == layer) {
            return Some(Slot::Function(m.function));
        }
        if let Some(g) = c.groups.iter().find(|g| g.is_key(module, control, layer)) {
            return Some(Slot::Group(g.name.clone()));
        }
        let layer = layer?;
        let knob = knob_of_press(control);
        let chosen_as = knob.as_deref().unwrap_or(control);
        let screened = screen_of_control(control).is_some() || old_display_of(c, module, chosen_as).is_some();
        match old_decision(c, layer, module, chosen_as) {
            Some(true) => old_slot_in(c, module, control, parent(layer)),
            Some(false) => None,
            None if screened => None,
            None => old_slot_in(c, module, control, parent(layer)),
        }
    }

    const MADE_KNOBS: [&str; 4] = ["knob0", "knob1", "knobpress0", "knobpress1"];
    const MADE_KEYS: [&str; 4] = ["key0", "key1", "key2", "key3"];

    /// A made file of three layers with functions, choices and displays drawn from `seed`, without
    /// any `option` line.
    fn made_file(seed: &mut u64) -> String {
        let mut next = |n: u64| {
            *seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (*seed >> 33) % n
        };
        let (knobs, keys) = (MADE_KNOBS, MADE_KEYS);
        let fns = ["vfo_a_volume", "rit_offset", "rotor_go", "nr_toggle"];
        let layers = ["A", "A/B", "C"];
        let mut text = String::from("layerkey:P1:key3:A\nin:A:layerkey:P1:key2:A/B\nlayerkey:D1:dialpress:C\n");
        for l in layers {
            text.push_str(&format!("ready:{l}\n"));
        }
        for _ in 0..next(6) {
            let l = ["", "in:A:", "in:A/B:", "in:C:"][next(4) as usize];
            let (m, ctl) = match next(3) {
                0 => ("K1", knobs[next(4) as usize]),
                1 => ("P1", keys[next(2) as usize]),
                _ => ("D1", ["dial", "dialpress"][next(2) as usize]),
            };
            text.push_str(&format!("{l}masterhub:{m}:{ctl}:{}\n", fns[next(4) as usize]));
        }
        for _ in 0..next(4) {
            let (m, ctl) = [("P1", keys[next(4) as usize]), ("K1", knobs[next(4) as usize]), ("D1", "dial")][next(3) as usize];
            let choice = if next(2) == 0 { "keep" } else { "empty" };
            text.push_str(&format!("in:{}:{choice}:{m}:{ctl}\n", layers[next(3) as usize]));
        }
        for _ in 0..next(3) {
            let (m, ctl) = [("K1", "knob0"), ("K1", "knob1"), ("D1", "dial")][next(3) as usize];
            let (sm, s) = [("P1", keys[next(4) as usize]), ("D1", "dial")][next(2) as usize];
            text.push_str(&format!("display:{m}:{ctl}:{sm}:{s}\n"));
        }
        text
    }

    /// Every control of a made file in every layer: what `now` does against what `then` gives.
    fn every_control_as(now: &SurfaceConfig, then: &dyn Fn(&str, &str, Option<&str>) -> Option<Slot>, text: &str) -> usize {
        let mut checked = 0;
        for l in [None, Some("A"), Some("A/B"), Some("C")] {
            for (m, ctl) in MADE_KNOBS.iter().map(|k| ("K1", *k)).chain(MADE_KEYS.iter().map(|k| ("P1", *k))).chain([("D1", "dial"), ("D1", "dialpress")]) {
                assert_eq!(now.slot("masterhub", m, ctl, l), then(m, ctl, l), "{m} {ctl} in {l:?}\n{text}");
                checked += 1;
            }
        }
        checked
    }

    /// Many made old files: read now, every control in every layer does what the rule of build 42
    /// gave it (knob presses under a knob with its own function, the dial on a screen on the way,
    /// screens with and without a choice).
    #[test]
    fn an_old_file_does_in_every_layer_what_it_did() {
        let mut seed: u64 = 0x5eed_2144_0045;
        let mut checked = 0;
        for _ in 0..400 {
            let text = made_file(&mut seed);
            let (old, _) = SurfaceConfig::parse(&format!("option:layered_displays:1\noption:keep_by_choice:1\n{text}"));
            let (new, _) = SurfaceConfig::parse(&text);
            checked += every_control_as(&new, &|m, ctl, l| old_slot(&old, m, ctl, l), &text);
        }
        assert!(checked > 10_000);
    }

    /// The rule of builds 43 to 104 (displays per layer, a control that is not a screen taking over
    /// what it does above unless chosen empty), kept here as the reference a file of those builds
    /// is held to.
    fn slot_104(c: &SurfaceConfig, module: &str, control: &str, active: Option<&str>) -> Option<Slot> {
        for l in chain(active) {
            if c.layer_keys.iter().any(|k| k.target == l && k.module == module && k.control == control) {
                return Some(Slot::LayerKey(l.to_string()));
            }
        }
        slot_in_104(c, module, control, active)
    }

    fn slot_in_104(c: &SurfaceConfig, module: &str, control: &str, layer: Option<&str>) -> Option<Slot> {
        if let Some(k) = c.layer_keys.iter().find(|k| k.within.as_deref() == layer && k.module == module && k.control == control) {
            return Some(Slot::LayerKey(k.target.clone()));
        }
        if let Some(m) = c.mappings.iter().find(|m| m.module == module && m.control == control && m.layer.as_deref() == layer) {
            return Some(Slot::Function(m.function));
        }
        if let Some(g) = c.groups.iter().find(|g| g.is_key(module, control, layer)) {
            return Some(Slot::Group(g.name.clone()));
        }
        let layer = layer?;
        let knob = knob_of_press(control);
        let chosen_as = knob.as_deref().unwrap_or(control);
        match c.decision(layer, module, chosen_as) {
            Some(true) => slot_in_104(c, module, control, parent(layer)),
            Some(false) => None,
            None if screen_of_control(control).is_some() => None,
            None => slot_in_104(c, module, control, parent(layer)),
        }
    }

    /// Many made files of builds 43 to 104 (displays per layer, no choice to keep): read now, every
    /// control in every layer does what it did, a knob, its press and the dial too; the choices that
    /// does it are written once and read back the same, and a layer made after it takes over nothing
    /// unchosen.
    #[test]
    fn a_file_of_build_104_does_in_every_layer_what_it_did() {
        let mut seed: u64 = 0x5eed_2144_0105;
        let (mut checked, mut kept) = (0, 0);
        for _ in 0..400 {
            let text = format!("option:layered_displays:1\n{}", made_file(&mut seed));
            let (then, _) = SurfaceConfig::parse(&format!("option:keep_by_choice:1\n{text}"));
            let (now, _) = SurfaceConfig::parse(&text);
            checked += every_control_as(&now, &|m, ctl, l| slot_104(&then, m, ctl, l), &text);
            kept += now.decisions.len() - then.decisions.len();
            // Written with its marker: read again, nothing more is added, and it does the same.
            let again = SurfaceConfig::parse(&now.to_text()).0;
            assert_eq!(again.decisions, now.decisions, "{text}");
            every_control_as(&again, &|m, ctl, l| slot_104(&then, m, ctl, l), &text);
            // A layer that comes after it: what is not its own is empty there.
            let mut later = again.clone();
            later.layer_keys.push(LayerKey { module: "P1".into(), control: "key1".into(), target: "N".into(), within: None, other: None });
            for (m, ctl) in MADE_KNOBS.iter().map(|k| ("K1", *k)).chain(MADE_KEYS.iter().map(|k| ("P1", *k))) {
                if (m, ctl) != ("P1", "key1") {
                    assert_eq!(later.slot("masterhub", m, ctl, Some("N")), None, "{m} {ctl} in a new layer\n{text}");
                }
            }
        }
        assert!(checked > 10_000);
        assert!(kept > 100, "the files had knobs that took over: {kept}");
    }

    /// A file of build 104 with a layer on one panel: what is kept there is of that panel only, so
    /// no other panel gets a layer of that name from it, and each panel's knob still does in its own
    /// layer what it did. Read twice, and written and read again.
    #[test]
    fn a_file_of_build_104_keeps_on_the_panel_of_the_layer_only() {
        let text = "option:layered_displays:1\n\
             masterhub:K1:knob0:vfo_a_volume\n\
             streonor:S6:knob0:radio2_volume\n\
             n4pro:N4:knob0:vfo_a_tune\n\
             layerkey:N4:key9:L\n\
             ready:L\n\
             layerkey:P1:key10:M\n\
             ready:M\n";
        let kept = |c: &SurfaceConfig| {
            let mut k: Vec<(String, String)> = c.decisions.iter().map(|d| (d.layer.clone(), d.module.clone())).collect();
            k.sort();
            k
        };
        let first = SurfaceConfig::parse(text).0;
        for c in [first.clone(), SurfaceConfig::parse(text).0, SurfaceConfig::parse(&first.to_text()).0] {
            assert_eq!(kept(&c), [("L".to_string(), "N4".to_string()), ("M".to_string(), "K1".to_string())]);
            assert!(c.layers_of(&|m| m == "S6").is_empty(), "the S6 has no layer");
            assert_eq!(c.layers_of(&|m| m == "N4"), ["L"]);
            assert_eq!(c.function_of("n4pro", "N4", "knob0", Some("L")), Some(RadioFunction::VfoATune));
            assert_eq!(c.function_of("masterhub", "K1", "knob0", Some("M")), Some(RadioFunction::VfoAVolume));
        }
    }

    /// Files of build 104, read now, do in every layer of their panel what build 104 itself
    /// answered for them (`mapping_build104.txt`, made once from that build): an opener and a back
    /// key, both pages of a swap key, a carousel on and off, a group's member with the group on
    /// and off, a layer under a name no line names, and three kinds of panel.
    #[test]
    fn files_of_build_104_do_what_build_104_said() {
        let cases = include_str!("mapping_build104.txt").replace("\r\n", "\n");
        let (mut text, mut config, mut on, mut checked) = (String::new(), None::<SurfaceConfig>, GroupsOn::default(), 0);
        let mut name = "";
        for line in cases.lines().filter(|l| !l.starts_with('#')) {
            if let Some(n) = line.strip_prefix("file ") {
                (name, config, on) = (n, None, GroupsOn::default());
                text.clear();
            } else if let Some(l) = line.strip_prefix("| ") {
                text.push_str(l);
                text.push('\n');
            } else {
                let c = config.get_or_insert_with(|| {
                    let (c, unread) = SurfaceConfig::parse(&text);
                    assert!(unread.is_empty(), "{name}: {unread:?}");
                    c
                });
                if let Some(groups) = line.strip_prefix("groups ") {
                    groups.split(' ').for_each(|g| on.toggle(c, g));
                    continue;
                }
                let (what, want) = line.strip_prefix("expect ").and_then(|l| l.split_once(" = ")).unwrap_or_else(|| panic!("{line}"));
                let f: Vec<&str> = what.split(' ').collect();
                let (dev, module, control) = (f[0], f[1], f[2]);
                let active = (f[3] != "-").then_some(f[3]);
                let off = GroupsOn::default();
                let now = format!(
                    "{:?} / {:?} / {:?}",
                    c.slot(dev, module, control, active),
                    c.turn_function(dev, module, control, active, &off),
                    c.turn_function(dev, module, control, active, &on)
                );
                assert_eq!(now, want, "{name}: {what}");
                checked += 1;
            }
        }
        assert_eq!(checked, 92);
    }

    /// A file of build 104 whose carousel goes to `A/B` without an `A`: the knob that did there
    /// what it does in the base still does, read and read again; no `A` comes on the tab, and a
    /// layer made after it takes over nothing.
    #[test]
    fn a_layer_under_a_name_no_line_names_takes_from_above_it() {
        let text = "option:layered_displays:1\nn4pro:N4:knob1:vfo_a_volume\ndisplay:N4:knob1:N4:key3\n\
                    n4pro:N4:knobpress1:rx1_audio\ninverse:N4:knobpress1:MUTE\nn4pro:N4:key0:nr_toggle\ncarousel:n4pro:N4:knob0:on:A/B\nready:A/B\n";
        let first = SurfaceConfig::parse(text).0;
        for c in [first.clone(), SurfaceConfig::parse(&first.to_text()).0] {
            assert_eq!(c.function_of("n4pro", "N4", "knob1", Some("A/B")), Some(RadioFunction::VfoAVolume));
            assert_eq!(c.display_now("N4", "knob1", Some("A/B")).map(|d| d.screen.as_str()), Some("key3"), "its screen with it");
            assert_eq!(c.inverse_of("n4pro", "N4", "knobpress1", Some("A/B")), Some("MUTE"), "its inverse with it");
            assert!(c.to_choose("n4pro", "A/B", "N4", "key0", &["key0"]), "the base's key is one to choose");
            assert_eq!(c.above_for("A/B", "N4"), None, "no A: the base is above it");
            assert_eq!(c.layers_of(&|m| m == "N4"), ["A/B"], "no A on the tab");
            let mut later = c.clone();
            assert!(later.set_layer_key(None, "N4", "key3", "N"));
            assert_eq!(later.function_of("n4pro", "N4", "knob1", Some("N")), None, "a new layer takes over nothing");
        }
        // With an A that is there, A is above: an empty A empties it.
        let (c, _) = SurfaceConfig::parse("option:layered_displays:1\noption:keep_by_choice:1\nn4pro:N4:knob1:vfo_a_volume\nlayerkey:N4:key1:A\nin:A:layerkey:N4:key2:A/B\nin:A/B:keep:N4:knob1\n");
        assert_eq!(c.above_for("A/B", "N4"), Some("A"));
        assert_eq!(c.function_of("n4pro", "N4", "knob1", Some("A/B")), None, "A has no keep");
    }

    /// The layer above is the one the control's own panel has: a layer `A` that only an S6 opens
    /// changes nothing for an N4 in its `A/B`, an `A` on the N4 itself does (by a layer key in it,
    /// a group key in it, or a function), and the tab and the rule agree on what a layer is. Each
    /// file read and read back.
    #[test]
    fn the_layer_above_is_the_panels_own() {
        let n4 = |m: &str| m == "N4";
        let base = "option:layered_displays:1\noption:keep_by_choice:1\nn4pro:N4:knob1:vfo_a_volume\ncarousel:n4pro:N4:knob0:on:A/B\nin:A/B:keep:N4:knob1\n";
        let read = |extra: &str| {
            let (c, unread) = SurfaceConfig::parse(&format!("{base}{extra}"));
            assert!(unread.is_empty(), "{extra}: {unread:?}");
            [c.clone(), SurfaceConfig::parse(&c.to_text()).0]
        };
        for c in read("").into_iter().chain(read("streonor:S6:key0:nr_toggle\nlayerkey:S6:button0:A\n")) {
            assert_eq!(c.above_for("A/B", "N4"), None, "no A on the N4");
            assert_eq!(c.function_of("n4pro", "N4", "knob1", Some("A/B")), Some(RadioFunction::VfoAVolume), "kept from the base");
            assert!(!c.layers_of(&n4).contains(&"A".to_string()));
        }
        for extra in ["in:A:layerkey:N4:key2:A/B\n", "in:A:group:G:N4:key4\n", "in:A:n4pro:N4:key5:mode_usb\n"] {
            for c in read(extra) {
                assert_eq!(c.above_for("A/B", "N4"), Some("A"), "{extra}");
                assert_eq!(c.function_of("n4pro", "N4", "knob1", Some("A/B")), None, "{extra}: A has no keep, so A/B keeps nothing");
                assert!(c.layers().contains(&"A".to_string()) && c.layers_of(&n4).contains(&"A".to_string()), "{extra}: a layer to both");
            }
        }
    }

    /// Choosing a screen in a layer under a name that is no layer of the panel takes the control
    /// shown on it from the base: kept it does there what it does in the base, emptied nothing.
    /// Twice on the same object.
    #[test]
    fn a_screen_chosen_under_a_missing_layer_takes_its_control_from_the_base() {
        let text = "option:layered_displays:1\noption:keep_by_choice:1\nn4pro:N4:knob1:vfo_a_volume\ndisplay:N4:knob1:N4:key3\ncarousel:n4pro:N4:knob0:on:A/B\n";
        let mut c = SurfaceConfig::parse(text).0;
        for pass in 0..2 {
            assert!(c.to_choose("n4pro", "A/B", "N4", "key3", &["key3"]), "pass {pass}: knob1 shows on it");
            c.decide_screen("A/B", "N4", "key3", true);
            assert_eq!(c.decision("A/B", "N4", "knob1"), Some(true), "pass {pass}");
            assert_eq!(c.function_of("n4pro", "N4", "knob1", Some("A/B")), Some(RadioFunction::VfoAVolume), "pass {pass}: kept");
            c.decide_screen("A/B", "N4", "key3", false);
            assert_eq!(c.decision("A/B", "N4", "knob1"), Some(false), "pass {pass}");
            assert_eq!(c.function_of("n4pro", "N4", "knob1", Some("A/B")), None, "pass {pass}: emptied");
        }
    }

    /// A layer's own key in a layer under a name that is no layer of its panel (a back key learned
    /// in a carousel's `A/B`) goes to the base, not to an `A` that is not there. Twice.
    #[test]
    fn a_back_key_under_a_missing_layer_goes_to_the_base() {
        let text = "option:layered_displays:1\noption:keep_by_choice:1\nn4pro:N4:key0:nr_toggle\ncarousel:n4pro:N4:knob0:on:A/B\nready:A/B:N4\nstreonor:S6:key0:nr_toggle\nlayerkey:S6:button0:A\n";
        let mut c = SurfaceConfig::parse(text).0;
        assert!(c.set_back_key("A/B", "N4", "key4"));
        let none = GroupsOn::default();
        for pass in 0..2 {
            assert_eq!(c.act("n4pro", "N4", "key4", Some(true), Some("A/B"), false, false, &none), Act::Layer(None), "pass {pass}");
            c = SurfaceConfig::parse(&c.to_text()).0;
        }
    }

    /// An old `ready` of `A/B` where the S6 opens `A` and the N4's carousel `A/B` is the N4's only,
    /// and an old file there gets no choice for the S6 in `A/B`: `A/B` is on the N4's tab only.
    /// Read and read back.
    #[test]
    fn an_old_ready_goes_to_the_panel_of_the_layer_itself() {
        let s6 = |m: &str| m == "S6";
        let n4 = |m: &str| m == "N4";
        let text = "option:layered_displays:1\nstreonor:S6:key0:nr_toggle\nstreonor:S6:knob0:vfo_a_volume\nlayerkey:S6:button0:A\nn4pro:N4:knob1:vfo_a_volume\ncarousel:n4pro:N4:knob0:on:A/B\nready:A/B\n";
        let first = SurfaceConfig::parse(text).0;
        for c in [first.clone(), SurfaceConfig::parse(&first.to_text()).0] {
            assert!(c.is_ready(Some("A/B"), &n4) && !c.is_ready(Some("A/B"), &s6));
            assert_eq!(c.ready.iter().filter(|r| r.layer == "A/B").count(), 1);
            assert_eq!((c.layers_of(&s6), c.layers_of(&n4)), (vec!["A".to_string()], vec!["A/B".to_string()]));
            assert!(!c.decisions.iter().any(|d| d.module == "S6" && d.layer == "A/B"), "{:?}", c.decisions);
            let mut later = c.clone();
            assert!(!later.set_ready("A/B", &s6), "the S6 has no A/B to make ready");
            assert!(!later.ready.iter().any(|r| r.module.as_deref() == Some("S6") && r.layer == "A/B"));
        }
    }

    /// A `ready` of a layer that is not there on its module's panel goes when the file is read: a
    /// layer of that name made later is set up first. Before and after saving.
    #[test]
    fn a_ready_without_its_layer_goes() {
        let n4 = |m: &str| m == "N4";
        let first = SurfaceConfig::parse("option:layered_displays:1\noption:keep_by_choice:1\nn4pro:N4:key0:nr_toggle\nready:old:N4\nstreonor:S6:key0:nr_toggle\nlayerkey:S6:button0:old\nready:old:S6\n").0;
        for c in [first.clone(), SurfaceConfig::parse(&first.to_text()).0] {
            let mut c = c;
            assert!(c.is_ready(Some("old"), &|m| m == "S6"), "the S6's old is there and stays ready");
            assert!(!c.is_ready(Some("old"), &n4));
            assert!(c.set_layer_key(None, "N4", "key9", "old"));
            assert!(!c.is_ready(Some("old"), &n4), "made again, set up first");
        }
    }

    /// A layer whose only line was an old wide strip is ready by its `ready` line, in both forms,
    /// once the strip is a meter: read and read back.
    #[test]
    fn a_ready_holds_for_a_layer_of_only_an_old_strip() {
        let n4 = |m: &str| m == "N4";
        for ready in ["ready:L:N4", "ready:L"] {
            let first = SurfaceConfig::parse(&format!("n4pro:N4:key0:nr_toggle\nin:L:wide:N4:meter\n{ready}\n")).0;
            for c in [first.clone(), SurfaceConfig::parse(&first.to_text()).0] {
                assert!(c.to_text().contains("in:L:n4pro:N4:strip0:rx1_meter"), "{ready}: the strip a meter");
                assert!(c.is_ready(Some("L"), &n4), "{ready}: ready");
            }
            // No zone free (each a group member's screen): no meter, no layer L, no ready.
            let groups = "group:G:N4:key0\nmember:G:N4:knob0:N4:strip0:rx1_volume\nmember:G:N4:knob1:N4:strip1:rx2_volume\nmember:G:N4:knob2:N4:strip2:drive\nmember:G:N4:knob3:N4:strip3:tune_drive\n";
            let (first, unread) = SurfaceConfig::parse(&format!("{groups}in:L:wide:N4:meter\n{ready}\n"));
            assert_eq!(unread, ["in:L:wide:N4:meter"], "{ready}");
            for c in [first.clone(), SurfaceConfig::parse(&first.to_text()).0] {
                assert!(c.layers_of(&n4).is_empty(), "{ready}: no layer L");
                assert!(c.ready.is_empty(), "{ready}: no ready");
            }
        }
    }

    /// The old display migration chooses for a panel only in a layer it had: an `A` that only the
    /// S6 has (by a LED, a view or a display there) gets no choice of the N4 and no tab on it,
    /// with or without `layered_displays`. Read and read back.
    #[test]
    fn an_old_display_is_chosen_for_only_in_its_panels_layers() {
        let n4 = |m: &str| m == "N4";
        for flag in ["", "option:layered_displays:1\n"] {
            for s6 in ["in:A:led:S6:key1:40", "in:A:view:S6:key1:spectrum", "in:A:display:S6:knob0:S6:key2"] {
                let text = format!("{flag}n4pro:N4:knob1:vfo_a_volume\nn4pro:N4:knob2:rx1_volume\ndisplay:N4:knob2:N4:key3\ncarousel:n4pro:N4:knob0:on:A/B\nstreonor:S6:key0:nr_toggle\n{s6}\n");
                let (first, unread) = SurfaceConfig::parse(&text);
                assert!(unread.is_empty(), "{s6}: {unread:?}");
                for c in [first.clone(), SurfaceConfig::parse(&first.to_text()).0] {
                    assert_eq!(c.layers_of(&n4), ["A/B"], "{flag}{s6}");
                    assert!(!c.decisions.iter().any(|d| d.layer == "A" && d.module == "N4"), "{flag}{s6}: {:?}", c.decisions);
                    assert_eq!(c.function_of("n4pro", "N4", "knob1", Some("A/B")), Some(RadioFunction::VfoAVolume), "{flag}{s6}: as in build 104");
                }
            }
        }
    }

    /// What the front-end tells of a module's kind is its panel: a Streonor whose only line is a
    /// layer key to `A` is no MasterHub module once it is known, so it does not change what a
    /// MasterHub knob keeps in its `A/B`; a MasterHub keypad with only layer keys stays of the
    /// MasterHub. Known, and read back (the file does not carry it).
    #[test]
    fn the_kind_the_front_end_tells_is_the_panel() {
        use crate::masterhub::Module;
        let text = "option:layered_displays:1\noption:keep_by_choice:1\nmasterhub:K1:knob1:vfo_a_volume\nin:A/B:masterhub:K1:key0:mode_usb\nin:A/B:keep:K1:knob1\nlayerkey:S6:button0:A\nlayerkey:P1:key3:M\n";
        let mut c = SurfaceConfig::parse(text).0;
        assert_eq!(c.above_for("A/B", "K1"), Some("A"), "untold, the S6 could be a MasterHub module");
        for pass in 0..2 {
            c.know("S6", Module::StreonorS6);
            c.know("P1", Module::Keypad);
            assert_eq!(c.same_panel("S6", "K1"), Some(false), "pass {pass}");
            assert_eq!(c.same_panel("P1", "K1"), Some(true), "pass {pass}: the keypad of the MasterHub");
            assert_eq!(c.above_for("A/B", "K1"), None, "pass {pass}");
            assert_eq!(c.function_of("masterhub", "K1", "knob1", Some("A/B")), Some(RadioFunction::VfoAVolume), "pass {pass}: kept from the base");
            let back = SurfaceConfig::parse(&c.to_text()).0;
            assert_eq!(back, c, "pass {pass}: equal by the lines");
            assert_eq!(back.panel_by_lines("S6"), None, "pass {pass}: not in the file");
            c = back;
        }
    }

    /// A layer made again within a session is set up first: once it went, the change saved (which
    /// drops a `ready` without its layer, as reading does) takes its `ready`, so it does not come
    /// back with it by a layer key, either page of a swap key or a carousel. A layer that stays (the
    /// carousel changed around it, its opener learned again) stays ready, and so does the S6's own
    /// `A` while the N4's goes and comes. Twice on the same config.
    #[test]
    fn a_layer_made_again_is_set_up_first() {
        let n4 = |m: &str| m == "N4";
        let s6 = |m: &str| m == "S6";
        let text = "option:layered_displays:1\noption:keep_by_choice:1\nn4pro:N4:key0:nr_toggle\ncarousel:n4pro:N4:knob0:on:A,C\nlayerkey:N4:key5:D\nstreonor:S6:key0:nr_toggle\nlayerkey:S6:button0:A\nready:A:N4\nready:C:N4\nready:D:N4\nready:A:S6\n";
        let fresh = || SurfaceConfig::parse(text).0;
        let list = |l: &[&str]| l.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        let saved = |c: &mut SurfaceConfig| c.drop_ready_without_layer();
        // The carousel changed around them, the opener learned again: still ready.
        let mut c = fresh();
        assert!(c.change_carousel("n4pro", "N4", "knob0", &list(&["A", "C", "E"])));
        assert!(c.set_layer_key(None, "N4", "key5", "D"));
        saved(&mut c);
        assert!(["A", "C", "D"].iter().all(|l| c.is_ready(Some(l), &n4)));
        // Gone and made again, four ways, each twice on the same config.
        type Make = fn(&mut SurfaceConfig) -> bool;
        let ways: [(&str, &str, Make); 4] = [
            ("a layer key", "A", |c| c.set_layer_key(None, "N4", "key6", "A")),
            ("a swap key's first page", "A", |c| c.set_swap_key("N4", "key7", "A", "F")),
            ("a swap key's second page", "A", |c| c.set_swap_key("N4", "key7", "F", "A")),
            ("the carousel", "A", |c| c.change_carousel("n4pro", "N4", "knob0", &["C".to_string(), "A".to_string()])),
        ];
        for (how, layer, make) in ways {
            let mut c = fresh();
            for pass in 0..2 {
                // Gone: out of the carousel, and the key of an earlier pass taken off.
                assert!(c.change_carousel("n4pro", "N4", "knob0", &list(&["C"])));
                c.layer_keys.retain(|k| !(k.module == "N4" && ["key6", "key7"].contains(&k.control.as_str())));
                saved(&mut c);
                assert!(!c.layers_of(&n4).contains(&layer.to_string()), "{how} pass {pass}: gone");
                assert!(make(&mut c), "{how} pass {pass}");
                saved(&mut c);
                assert!(!c.is_ready(Some(layer), &n4), "{how} pass {pass}: set up first");
                assert!(c.is_ready(Some("C"), &n4), "{how} pass {pass}: C stayed");
                assert!(c.is_ready(Some("A"), &s6), "{how} pass {pass}: the S6's own A stays");
                c.set_ready(layer, &n4);
                assert!(c.is_ready(Some(layer), &n4), "{how} pass {pass}: chosen");
            }
        }
    }

    /// A layer is reached by a carousel stop of its own or a key that opens exactly it, from the base
    /// or a layer reached; a key to the layer above, a loop of keys, a way back, another panel's key
    /// and a layer of only choices reach nothing.
    #[test]
    fn a_layer_is_reached_by_a_stop_or_a_key_into_it() {
        let text = "option:layered_displays:1\noption:keep_by_choice:1\nlayerkey:N4:key0:A\nin:A:layerkey:N4:key1:A/B\ncarousel:n4pro:N4:knob0:on:C\nlayerkey:S6:button0:Z\nback:D:N4:key4\nin:D:keep:N4:key5\nin:E:empty:N4:key6\n";
        let (c, unread) = SurfaceConfig::parse(text);
        assert!(unread.is_empty(), "{unread:?}");
        let n4 = |m: &str| m == "N4";
        // A loop of keys, which the file refuses, made in memory: it ends and reaches nothing.
        let mut c = c;
        let key = c.layer_keys[0].clone();
        c.layer_keys.push(LayerKey { within: Some("X".into()), control: "key2".into(), target: "Y".into(), ..key.clone() });
        c.layer_keys.push(LayerKey { within: Some("Y".into()), control: "key3".into(), target: "X".into(), ..key });
        let c = c;
        for pass in 0..2 {
            let got: Vec<bool> = ["A", "A/B", "C", "C/1", "X", "Y", "Z", "D", "E"].iter().map(|l| c.reachable(l, &n4)).collect();
            assert_eq!(got, [true, true, true, false, false, false, false, false, false], "pass {pass}");
        }
        let mut c = c;
        c.layer_keys.retain(|k| k.target != "A/B");
        assert!(c.reachable("A", &n4) && !c.reachable("A/B", &n4), "a key to the layer above is no way into it");
    }

    /// A layer is reached the way a press goes, also back out of a layer under it: by its back key
    /// or by the key that opened it, both into the layer above. And by a key a layer keeps from the
    /// one above it, which it does not without that choice. Twice each.
    #[test]
    fn a_layer_is_reached_back_out_of_one_under_it_and_by_a_key_kept_from_above() {
        let n4 = |m: &str| m == "N4";
        let base = "option:layered_displays:1\noption:keep_by_choice:1\ncarousel:n4pro:N4:knob0:on:A/B,C\nin:A:keep:N4:key9\n";
        for pass in 0..2 {
            for (extra, reached) in [("", false), ("back:A/B:N4:key4\n", true), ("in:A:layerkey:N4:key1:A/B\n", true)] {
                let (c, unread) = SurfaceConfig::parse(&format!("{base}{extra}"));
                assert!(unread.is_empty(), "{unread:?}");
                assert_eq!(c.reachable("A", &n4), reached, "pass {pass} {extra:?}: A from A/B");
                // As a press there goes.
                let back = ["key4", "key1"].iter().any(|k| c.act("n4pro", "N4", k, Some(true), Some("A/B"), false, false, &GroupsOn::default()) == Act::Layer(Some("A".into())));
                assert_eq!(back, reached, "pass {pass} {extra:?}: a press in A/B");
            }
            for (choice, reached) in [("keep", true), ("empty", false)] {
                let text = format!("{base}in:A:layerkey:N4:key2:A/C\nin:A/B:{choice}:N4:key2\nin:A/C:keep:N4:key8\n");
                let (c, unread) = SurfaceConfig::parse(&text);
                assert!(unread.is_empty(), "{unread:?}");
                assert_eq!((c.reachable("A/C", &n4), c.reachable("A", &n4)), (reached, reached), "pass {pass} {choice}: A/C from A/B, and A back out of it");
            }
        }
    }

    /// A layer key on the key that opened its layer, free there once that layer has a back key, is
    /// read back from the file as it was written. Twice.
    #[test]
    fn a_layer_key_on_the_opener_beside_a_back_key_is_read_back() {
        let text = "option:layered_displays:1\noption:keep_by_choice:1\nlayerkey:N4:key0:A\nback:A:N4:key4\n";
        let mut c = SurfaceConfig::parse(text).0;
        assert!(c.set_layer_key(Some("A"), "N4", "key0", "A/B"));
        assert!(c.set_in(Some("A/B"), "n4pro", "N4", "key1", RadioFunction::ModeCycle));
        let mut written = c.to_text();
        for pass in 0..2 {
            let (read, unread) = SurfaceConfig::parse(&written);
            assert!(unread.is_empty(), "pass {pass}: {unread:?}");
            assert_eq!(read, c, "pass {pass}: as it was");
            assert!(read.reachable("A/B", &|m| m == "N4"), "pass {pass}: A/B still reached");
            written = read.to_text();
        }
    }

    /// A swipe list on an N4 Pro: the four knobs are its first places and a place past them has
    /// lines of its own; the list runs over the knobs that are free, a knob keeping its place when it
    /// is the carousel's or its press is a layer key or the way back; every part of a knob (turn,
    /// press, zone) goes to the same place, no further than the list's end; a layer without a place
    /// past the knobs has no list, and a control of another kind stays as it is. Read back from the
    /// file, twice.
    #[test]
    fn a_swipe_list_runs_over_the_free_knobs_to_its_end() {
        let text = "option:layered_displays:1\noption:keep_by_choice:1\nlayerkey:N4:key0:L\n\
                    in:L:n4pro:N4:knob0:drive\nin:L:n4pro:N4:knob1:tx_gain\nin:L:n4pro:N4:knob4:nr_level\n\
                    in:L:n4pro:N4:knobpress4:nr_toggle\nin:L:n4pro:N4:knob5:vfo_a_volume\n\
                    in:L:display:N4:knob5:N4:strip5\nready:L:N4\nlayerkey:N4:key1:M\nin:M:n4pro:N4:knob0:drive\nready:M:N4\n";
        let mut written = text.to_string();
        for pass in 0..2 {
            let (c, unread) = SurfaceConfig::parse(&written);
            assert!(unread.is_empty(), "pass {pass}: {unread:?}");
            let list = c.swipe_list("N4", Some("L")).expect("a list in L");
            assert_eq!((list.places.clone(), list.knobs.clone(), list.last_first()), (vec![0, 1, 2, 3, 4, 5], vec![0, 1, 2, 3], 2), "pass {pass}");
            assert_eq!(c.swipe_list("N4", Some("M")), None, "pass {pass}: no place past the knobs, no list");
            assert_eq!(c.swipe_list("N4", None), None, "pass {pass}: nor in the base");
            let at = |control: &str, first| c.swiped("N4", control, Some("L"), first).unwrap_or_default();
            assert_eq!([at("knob0", 0), at("knobpress0", 0), at("strip3", 0)], ["knob0", "knobpress0", "strip3"], "pass {pass}: at the start as they are");
            assert_eq!([at("knob0", 2), at("knobpress0", 2), at("strip0", 2), at("knob3", 2)], ["knob2", "knobpress2", "strip2", "knob5"], "pass {pass}: two on");
            assert_eq!([at("knob0", 9), at("knob3", 9)], ["knob2", "knob5"], "pass {pass}: no further than the end");
            assert_eq!([at("key0", 2), at("swipe", 2)], ["key0", "swipe"], "pass {pass}: another control as it is");
            assert_eq!(c.function_of("n4pro", "N4", &at("knob3", 1), Some("L")), Some(RadioFunction::NrLevel), "pass {pass}: the place's function");
            assert_eq!(c.function_of("n4pro", "N4", &at("knobpress3", 1), Some("L")), Some(RadioFunction::NrToggle), "pass {pass}: with its press");
            assert!(c.is_list_place("N4", "knobpress1", Some("L")) && c.is_list_place("N4", "knob4", Some("M")), "pass {pass}: places");
            assert!(!c.is_list_place("N4", "knob1", Some("M")) && !c.is_list_place("N4", "key2", Some("L")), "pass {pass}: no places");
            assert_eq!((c.new_place("N4", "knobpress2", Some("L")), c.new_place("N4", "knob0", Some("M")), c.new_place("N4", "key0", Some("M"))), (Some("knobpress6".into()), Some("knob4".into()), None), "pass {pass}: the next place");
            written = c.to_text();
        }
        // The carousel's knob keeps its place, and so does a knob whose press is a layer key; the
        // list goes over the others.
        let (c, _) = SurfaceConfig::parse(&format!("{text}carousel:n4pro:N4:knob0:on:L,M\nin:L:layerkey:N4:knobpress2:L/X\nin:L/X:n4pro:N4:key3:mode_usb\nready:L/X:N4\n"));
        let list = c.swipe_list("N4", Some("L")).expect("a list");
        assert_eq!((list.places.clone(), list.knobs.clone()), (vec![1, 3, 4, 5], vec![1, 3]));
        let at = |control: &str, first| c.swiped("N4", control, Some("L"), first).unwrap_or_default();
        assert_eq!([at("knob0", 2), at("knobpress2", 2), at("knob1", 2), at("strip3", 2)], ["knob0", "knobpress2", "knob4", "strip5"]);
        assert!(c.reachable("L/X", &|m| m == "N4"), "its layer key reached");
        assert!(!c.is_list_place("N4", "knob0", Some("L")) && !c.is_list_place("N4", "knobpress2", Some("L")), "a knob that keeps its place is none");
        assert!(c.is_list_place("N4", "knob1", Some("L")) && c.is_list_place("N4", "strip3", Some("L")));
    }

    /// The carousel's knob goes with the swipe list while the carousel is off, with its turn and
    /// its zone, and keeps its place while it is on; its press is the carousel's switch wherever the
    /// list is, and the press of another knob at its place does nothing. As on the owner's panel: the
    /// carousel on the last knob, off, with the base, and a fifth place. Switched off, on and off
    /// again in one config, the list swiped to its end each time.
    #[test]
    fn the_carousel_knob_goes_with_the_list_while_it_is_off() {
        let text = "option:layered_displays:1\noption:keep_by_choice:1\n\
                    in:L:n4pro:N4:knob0:drive\nin:L:n4pro:N4:knob3:tx_gain\nin:L:n4pro:N4:knob4:nr_level\n\
                    in:L:n4pro:N4:knobpress4:nr_toggle\nin:L:display:N4:knob4:N4:strip4\nready:L:N4\nlayerkey:N4:key0:L\n\
                    carousel:n4pro:N4:knob3:off:L,M:base\nlayerkey:N4:key1:M\nin:M:n4pro:N4:knob0:drive\nready:M:N4\n";
        let mut c = SurfaceConfig::parse(text).0;
        assert!(c.carousel_of("N4").is_some_and(|k| !k.on), "read as off");
        for (pass, on) in [false, true, false].into_iter().enumerate() {
            c.carousels.iter_mut().for_each(|k| k.on = on);
            let at = |control: &str, first| c.swiped("N4", control, Some("L"), first);
            let list = c.swipe_list("N4", Some("L")).expect("a list");
            if on {
                assert_eq!((list.places.clone(), list.knobs.clone()), (vec![0, 1, 2, 4], vec![0, 1, 2]), "pass {pass}: on, the knob keeps its place");
                assert_eq!([at("knob3", 1), at("strip3", 1), at("knobpress3", 1)], [Some("knob3".into()), Some("strip3".into()), Some("knobpress3".into())], "pass {pass}");
                assert_eq!(at("knob2", 1).as_deref(), Some("knob4"), "pass {pass}: over the others");
                assert!(!c.is_list_place("N4", "knob3", Some("L")) && !c.is_list_place("N4", "strip3", Some("L")), "pass {pass}");
            } else {
                assert_eq!((list.places.clone(), list.knobs.clone()), (vec![0, 1, 2, 3, 4], vec![0, 1, 2, 3]), "pass {pass}: off, all four go");
                assert_eq!([at("knob3", 1), at("strip3", 1)], [Some("knob4".into()), Some("strip4".into())], "pass {pass}: its turn and zone go");
                assert_eq!(at("knobpress3", 1).as_deref(), Some("knobpress3"), "pass {pass}: its press is the carousel's");
                assert_eq!(at("knobpress2", 1), None, "pass {pass}: a press at the carousel knob's place is nothing");
                assert_eq!(at("knob2", 1).as_deref(), Some("knob3"), "pass {pass}: its turn is a place");
                assert_eq!(c.function_of("n4pro", "N4", "knob3", Some("L")), Some(RadioFunction::TxGain), "pass {pass}");
                assert!(c.is_list_place("N4", "strip3", Some("L")), "pass {pass}: its zone is a place");
                assert!(!c.is_list_place("N4", "knob3", Some("L")) && !c.is_list_place("N4", "knobpress3", Some("L")), "pass {pass}: its turn and press are the carousel's");
            }
            assert_eq!(c.is_list_place("N4", "knob2", Some("L")), true, "pass {pass}");
        }
    }

    /// A new place comes after every place the layer names, also one with only a screen or a view;
    /// none while every knob keeps its place, so one there is never written over. The colour of a
    /// place goes round four by its number.
    #[test]
    fn a_new_place_never_writes_over_one_and_the_colours_go_round_four() {
        let text = "option:layered_displays:1\noption:keep_by_choice:1\nlayerkey:N4:key0:L\n\
                    in:L:n4pro:N4:knob4:drive\nin:L:display:N4:knob6:N4:strip6\nready:L:N4\n";
        let c = SurfaceConfig::parse(text).0;
        assert_eq!(c.new_place("N4", "knob1", Some("L")).as_deref(), Some("knob7"), "after the screen of knob6");
        let to_a_higher = SurfaceConfig::parse(&format!("{text}in:L:display:N4:knob0:N4:strip9\n")).0;
        assert_eq!(to_a_higher.new_place("N4", "knob1", Some("L")).as_deref(), Some("knob10"), "after a screen shown from a lower knob");
        let mut with_view = c.clone();
        with_view.views.push(ViewChoice { layer: Some("L".into()), module: "N4".into(), control: "strip9".into(), view: View::Spectrum });
        assert_eq!(with_view.new_place("N4", "strip0", Some("L")).as_deref(), Some("strip10"), "after a view");
        assert_eq!(c.new_place("N4", "knob1", Some("M")).as_deref(), Some("knob4"), "the first past the knobs");
        assert_eq!((0..6).map(|n| c.list_colour("N4", &format!("knob{n}"), Some("L"))).collect::<Vec<_>>(), [Some(0), Some(1), Some(2), Some(3), Some(0), None]);
        assert_eq!((c.list_colour("N4", "strip4", Some("L")), c.list_colour("N4", "key0", Some("L")), c.list_colour("N4", "knob0", None)), (Some(0), None, None));
        // Every knob a way into a layer: no new place, and knob4 stays as it was.
        let mut full = text.to_string();
        for n in 0..4 {
            full.push_str(&format!("in:L:layerkey:N4:knobpress{n}:L/K{n}\nin:L/K{n}:n4pro:N4:key3:mode_usb\nready:L/K{n}:N4\n"));
        }
        let c = SurfaceConfig::parse(&full).0;
        assert!(!c.has_a_free_knob("N4", Some("L")));
        assert_eq!(c.new_place("N4", "knob1", Some("L")), None);
        assert_eq!(c.function_of("n4pro", "N4", "knob4", Some("L")), Some(RadioFunction::Drive));
    }

    /// A `ready` kept at the start because a module's panel was not known (a S6 with only a layer
    /// key names no device) goes once its kind is told: a layer of that name made on the S6 after
    /// it, by renaming or by a layer key, is set up first; the MasterHub's own ready `A` stays.
    /// Twice, each from the file again.
    #[test]
    fn a_ready_kept_for_an_unknown_panel_goes_when_its_kind_is_told() {
        use crate::masterhub::Module;
        let text = "option:layered_displays:1\noption:keep_by_choice:1\nmasterhub:K1:knob1:vfo_a_volume\nlayerkey:K1:key0:A\nin:A:masterhub:K1:knob1:rx1_volume\nlayerkey:S6:button0:B\nready:A:K1\nready:A:S6\n";
        let s6 = |m: &str| m == "S6";
        let hub = |m: &str| m == "K1";
        for make in ["rename", "layer key"] {
            for pass in 0..2 {
                let mut c = SurfaceConfig::parse(text).0;
                assert!(c.ready.iter().any(|r| r.layer == "A" && r.module.as_deref() == Some("S6")), "{make} pass {pass}: kept while the S6 is not known");
                c.know("S6", Module::StreonorS6);
                assert!(!c.ready.iter().any(|r| r.module.as_deref() == Some("S6")), "{make} pass {pass}: gone once it is");
                assert!(c.is_ready(Some("A"), &hub), "{make} pass {pass}: the MasterHub's own stays");
                match make {
                    "rename" => assert_eq!(c.rename_layer("B", "A", &s6).as_deref(), Some("A")),
                    _ => assert!(c.set_layer_key(None, "S6", "button1", "A")),
                }
                assert!(!c.is_ready(Some("A"), &s6), "{make} pass {pass}: the S6's A is set up first");
            }
        }
    }

    /// The layer above two steps up: `A/B/C` with no `A/B` takes from `A`, which keeps from the
    /// base. Read and read back.
    #[test]
    fn the_layer_above_can_be_two_steps_up() {
        let text = "option:layered_displays:1\noption:keep_by_choice:1\nn4pro:N4:knob1:vfo_a_volume\nlayerkey:N4:key1:A\nin:A:keep:N4:knob1\ncarousel:n4pro:N4:knob0:on:A/B/C\nin:A/B/C:keep:N4:knob1\n";
        let first = SurfaceConfig::parse(text).0;
        for c in [first.clone(), SurfaceConfig::parse(&first.to_text()).0] {
            assert_eq!(c.above_for("A/B/C", "N4"), Some("A"));
            assert_eq!(c.function_of("n4pro", "N4", "knob1", Some("A/B/C")), Some(RadioFunction::VfoAVolume));
        }
    }

    /// A module that has only a carousel is of the panel its device says: two N4 Pros that each
    /// open a layer of one name with their carousel are both ready by one old `ready`, and a
    /// MasterHub knob gets no choice in the N4's layer. Read twice.
    #[test]
    fn a_carousel_tells_the_panel_of_its_module() {
        let two = "option:layered_displays:1\ncarousel:n4pro:NA:knob0:on:RX1\ncarousel:n4pro:NB:knob0:on:RX1\nready:RX1\n";
        let mixed = "option:layered_displays:1\ncarousel:n4pro:N4:knob0:on:RX1\nmasterhub:K1:knob0:vfo_a_volume\nready:RX1\n";
        for _ in 0..2 {
            let (c, _) = SurfaceConfig::parse(two);
            assert_eq!(c.same_panel("NA", "NB"), Some(false));
            assert!(c.is_ready(Some("RX1"), &|m| m == "NA") && c.is_ready(Some("RX1"), &|m| m == "NB"));
            let (c, _) = SurfaceConfig::parse(mixed);
            assert!(!c.decisions.iter().any(|d| d.module == "K1"), "{:?}", c.decisions);
            assert!(c.layers_of(&|m| m == "K1").is_empty(), "no layer for the MasterHub");
        }
    }

    /// An old `ready` of a layer no key opens holds for each panel with lines in it, apart:
    /// renamed, chosen again or removed on one panel, the other stays ready. One for a layer under
    /// one that is there, which nothing else names, is on no tab. Twice on the same object.
    #[test]
    fn an_old_ready_without_an_opener_is_each_panels_own() {
        let text = "option:layered_displays:1\noption:keep_by_choice:1\nin:RX1:streonor:S6:key1:mode_usb\nin:RX1:n4pro:N4:key1:mode_lsb\nready:RX1\n";
        let (s6, n4) = (|m: &str| m == "S6", |m: &str| m == "N4");
        let (mut c, _) = SurfaceConfig::parse(text);
        for pass in 0..2 {
            assert!(c.is_ready(Some("RX1"), &s6) && c.is_ready(Some("RX1"), &n4), "pass {pass}");
            assert_eq!(c.rename_layer("RX1", "X", &n4).as_deref(), Some("X"));
            assert!(c.is_ready(Some("RX1"), &s6) && c.is_ready(Some("X"), &n4), "pass {pass}: renamed on the N4");
            assert_eq!(c.rename_layer("X", "RX1", &n4).as_deref(), Some("RX1"));
            c.reset_layer("RX1", &n4);
            assert!(c.is_ready(Some("RX1"), &s6) && !c.is_ready(Some("RX1"), &n4), "pass {pass}: chosen again on the N4");
            assert!(c.set_ready("RX1", &n4));
        }
        assert!(c.remove_layer("RX1", &n4));
        assert!(c.is_ready(Some("RX1"), &s6) && !c.is_ready(Some("RX1"), &n4), "removed on the N4");
        let (c, _) = SurfaceConfig::parse("option:layered_displays:1\noption:keep_by_choice:1\nn4pro:N4:knob1:vfo_a_tune\ncarousel:n4pro:N4:knob0:on:A\nready:A\nready:A/B\n");
        assert_eq!(c.layers_of(&n4), ["A"], "A/B is no layer");
        assert!(!c.to_text().contains("ready:A/B"));
        // A `ready` of a layer that is gone, written per panel, makes no tab either.
        let (c, _) = SurfaceConfig::parse("option:layered_displays:1\noption:keep_by_choice:1\nn4pro:N4:key0:nr_toggle\nready:old:N4\n");
        assert!(c.layers_of(&n4).is_empty(), "{:?}", c.layers_of(&n4));
    }

    /// A back key learned again on a panel replaces that panel's back key of the layer, not
    /// another panel's of a layer of the same name. Twice.
    #[test]
    fn a_back_key_replaces_its_own_panels_only() {
        let (mut c, _) = SurfaceConfig::parse("option:layered_displays:1\noption:keep_by_choice:1\nstreonor:S6:key0:nr_toggle\nn4pro:N4:key0:nr_toggle\nlayerkey:S6:button0:RX1\nlayerkey:N4:key9:RX1\n");
        let (s6, n4) = (|m: &str| m == "S6", |m: &str| m == "N4");
        assert!(c.set_back_key("RX1", "S6", "key5"));
        for (pass, key) in ["key6", "key7"].into_iter().enumerate() {
            assert!(c.set_back_key("RX1", "N4", "key4"));
            assert!(c.set_back_key("RX1", "N4", key));
            assert_eq!(c.back_key("RX1", &n4).map(|b| b.control.as_str()), Some(key), "pass {pass}: the N4's replaced");
            assert_eq!(c.back_keys.iter().filter(|b| b.module == "N4").count(), 1, "pass {pass}");
            assert_eq!(c.back_key("RX1", &s6).map(|b| b.control.as_str()), Some("key5"), "pass {pass}: the S6's stays");
        }
    }

    /// A file of build 104 with a layer no key opens but with lines in it: a knob of that panel
    /// that took over there is kept, one that has its own function there is not, and a knob of
    /// another panel gets nothing.
    #[test]
    fn a_file_of_build_104_keeps_in_a_layer_without_an_opener() {
        let text = "option:layered_displays:1\n\
             n4pro:N4:knob0:vfo_a_tune\n\
             n4pro:N4:knob1:vfo_a_volume\n\
             streonor:S6:knob0:radio2_volume\n\
             in:L:n4pro:N4:knob1:rit_offset\n\
             in:L:n4pro:N4:key1:mode_usb\n";
        let (c, _) = SurfaceConfig::parse(text);
        let mut kept: Vec<(&str, &str, &str, bool)> = c.decisions.iter().map(|d| (d.layer.as_str(), d.module.as_str(), d.control.as_str(), d.keep)).collect();
        kept.sort();
        assert_eq!(kept, [("L", "N4", "knob0", true)]);
        assert_eq!(c.function_of("n4pro", "N4", "knob0", Some("L")), Some(RadioFunction::VfoATune));
        assert_eq!(c.function_of("n4pro", "N4", "knob1", Some("L")), Some(RadioFunction::RitOffset));
    }

    /// An old file with a knob shown on the dial whose press opens a layer: there it was kept, in
    /// that layer and below, and it still is.
    #[test]
    fn an_old_file_keeps_a_knob_on_the_dial_whose_press_opens_the_layer() {
        let (c, unread) = SurfaceConfig::parse(
            "masterhub:K1:knob0:vfo_a_volume\n\
             layerkey:D1:dialpress:tune\n\
             ready:tune\n\
             in:tune:layerkey:P1:key1:tune/sub\n\
             ready:tune/sub\n\
             display:K1:knob0:D1:dial\n",
        );
        assert!(unread.is_empty(), "{unread:?}");
        for l in [Some("tune"), Some("tune/sub")] {
            assert_eq!(c.function_of("masterhub", "K1", "knob0", l), Some(RadioFunction::VfoAVolume), "{l:?}");
        }
    }

    /// Choosing the keys of a new layer reads the screens of the layer above only: a screen the
    /// same control has in another layer plays no part.
    #[test]
    fn choosing_a_new_layer_reads_the_screens_of_the_layer_above() {
        let (mut c, _) = SurfaceConfig::parse(
            "option:layered_displays:1\n\
             masterhub:K1:knob0:vfo_a_volume\n\
             layerkey:P1:key10:A\n\
             ready:A\n\
             in:A:masterhub:K1:knob0:rit_offset\n\
             in:A:layerkey:P1:key1:A/sub\n\
             display:K1:knob0:P1:key7\n\
             in:A:display:K1:knob0:P1:key6\n",
        );
        assert!(c.to_choose("masterhub", "A/sub", "P1", "key6", &["key6"]), "knob0 of A shows on key6");
        assert!(!c.to_choose("masterhub", "A/sub", "P1", "key7", &["key7"]), "the base's key7 is not A's");
        c.decide_screen("A/sub", "P1", "key6", true);
        c.decide_screen("A/sub", "P1", "key7", false);
        assert_eq!(c.function_of("masterhub", "K1", "knob0", Some("A/sub")), Some(RadioFunction::RitOffset));
    }

    /// A screen chosen, changed or taken away in one layer changes no function anywhere, and no
    /// screen in a layer that does not take that control from there.
    #[test]
    fn a_screen_in_one_layer_leaves_the_others() {
        let (base, _) = SurfaceConfig::parse(
            "option:layered_displays:1\n\
             masterhub:K1:knob0:vfo_a_volume\n\
             masterhub:K1:knob1:vfo_b_volume\n\
             masterhub:K1:knob2:rotor_target\n\
             layerkey:P1:key10:menu\n\
             in:menu:keep:K1:knob1\n\
             ready:menu\n\
             in:menu/RX1:masterhub:K1:knob0:rit_offset\n\
             ready:menu/RX1\n\
             in:menu/FT:masterhub:K1:knob0:yaesu_volume\n\
             ready:menu/FT\n\
             display:K1:knob0:P1:key5\n\
             in:menu/RX1:display:K1:knob0:P1:key6\n",
        );
        let layers = [None, Some("menu"), Some("menu/RX1"), Some("menu/FT")];
        let controls = ["knob0", "knobpress0", "knob1", "knob2", "key5", "key6", "key7"];
        let state = |c: &SurfaceConfig| -> Vec<(Option<Slot>, Option<String>)> {
            layers
                .iter()
                .flat_map(|l| controls.iter().map(move |k| (*l, *k)))
                .map(|(l, k)| (c.slot("masterhub", if k.starts_with("key") { "P1" } else { "K1" }, k, l), c.display_now("K1", k, l).map(|d| d.screen.clone())))
                .collect()
        };
        let before = state(&base);
        // knob2 has no screen yet: one chosen for it in the base must not empty it below.
        let changes = [
            (Some("menu/RX1"), "knob0", Some("key7")),
            (Some("menu/RX1"), "knob0", None),
            (Some("menu/FT"), "knob0", Some("key7")),
            (None, "knob2", Some("key8")),
        ];
        for (layer, knob, screen) in changes {
            let mut c = base.clone();
            match screen {
                Some(s) => assert!(c.set_display(layer, "K1", knob, "P1", s)),
                None => c.displays.retain(|d| d.layer.as_deref() != layer),
            }
            let after = state(&c);
            for (i, (b, a)) in before.iter().zip(&after).enumerate() {
                let l = layers[i / controls.len()];
                let k = controls[i % controls.len()];
                assert_eq!(b.0, a.0, "the function of {k} in {l:?} after a change in {layer:?}");
                if l != layer && !(layer.is_none() && k == knob) {
                    assert_eq!(b.1, a.1, "the screen of {k} in {l:?} after a change in {layer:?}");
                }
            }
        }
        // And a change in the base leaves the layers with their own function as they were.
        let mut c = base.clone();
        assert!(c.set_display(None, "K1", "knob0", "P1", "key9"));
        assert_eq!(c.display_now("K1", "knob0", Some("menu/RX1")).map(|d| d.screen.as_str()), Some("key6"));
        assert_eq!(c.display_now("K1", "knob0", Some("menu/FT")), None);
    }

    /// A group going on puts its member where its control's own screen was, so the other
    /// controls keep their place in the list, and so their colour.
    #[test]
    fn a_group_going_on_leaves_the_others_in_place() {
        let mut c = SurfaceConfig::default();
        for k in 0..3 {
            c.set("masterhub", "K1", &format!("knob{k}"), RadioFunction::VfoAVolume);
            assert!(c.set_display(None, "K1", &format!("knob{k}"), "P1", &format!("key{k}")));
        }
        assert!(c.set_group(None, "g", "P1", "key9"));
        assert!(c.add_member("g", "K1", "knob1", "P1", "key7", RadioFunction::Drive));
        assert!(c.add_member("g", "K2", "knob0", "P1", "key8", RadioFunction::Drive));
        let mut on = GroupsOn::default();
        let screens = |on: &GroupsOn| -> Vec<String> { c.links("masterhub", None, on).into_iter().map(|l| l.3).collect() };
        assert_eq!(screens(&on), ["key0", "key1", "key2"]);
        on.toggle(&c, "g");
        assert_eq!(screens(&on), ["key0", "key7", "key2", "key8"], "a member without a screen of its own comes last");
    }

    /// The press of a knob whose carousel is switched by a key chosen for it keeps what is on it (a
    /// PTT in a layer, a layer key in the base): read with the carousel's line before or after its
    /// lines, written and read back the same, and through a change of the carousel's list. Only when
    /// the carousel goes back to that press is it cleared, and then for good. Twice.
    #[test]
    fn the_own_press_stays_while_a_key_switches_the_carousel() {
        let carousel = "carousel:masterhub:K1:knob0:on:A,B:switch:P1:key6\n";
        let own = "ready:A\nready:B\nin:A:masterhub:K1:knobpress0:ptt\nlayerkey:K1:knobpress0:C\n";
        let kept = |c: &SurfaceConfig| {
            let ptt = c.slot("masterhub", "K1", "knobpress0", Some("A")) == Some(Slot::Function(RadioFunction::Ptt));
            let key = c.layer_keys.iter().any(|k| k.module == "K1" && k.control == "knobpress0" && k.target == "C");
            ptt && key
        };
        for text in [format!("{carousel}{own}"), format!("{own}{carousel}")] {
            let (mut c, unread) = SurfaceConfig::parse(&text);
            assert!(unread.is_empty(), "{unread:?}");
            for pass in 0..2 {
                assert!(kept(&c), "pass {pass}: read");
                let (back, unread) = SurfaceConfig::parse(&c.to_text());
                assert!(unread.is_empty(), "{unread:?}");
                assert_eq!(back, c, "pass {pass}: written and read back");
                let list = if pass == 0 { ["B", "A"] } else { ["A", "B"] }.map(str::to_string);
                assert!(c.change_carousel("masterhub", "K1", "knob0", &list));
                assert!(kept(&c), "pass {pass}: through a change of its list");
                assert_eq!(SurfaceConfig::parse(&c.to_text()).0, c, "pass {pass}: and read back");
            }
            let mut own_again = c.clone();
            for pass in 0..2 {
                assert!(own_again.set_carousel_switch("K1", None), "pass {pass}");
                assert_eq!(own_again.slot("masterhub", "K1", "knobpress0", Some("A")), Some(Slot::CarouselSwitch), "pass {pass}");
                assert!(!own_again.layer_keys.iter().any(|k| k.control == "knobpress0"), "pass {pass}: its press is the switch now");
                assert!(!own_again.mappings.iter().any(|m| m.control == "knobpress0"), "pass {pass}");
            }
        }
        // Moved to another knob without a key chosen: that knob's press is the switch from then on.
        let (mut c, _) = SurfaceConfig::parse("carousel:masterhub:K1:knob0:on:A,B\nready:A\nready:B\nmasterhub:K1:knobpress1:ptt\n");
        for pass in 0..2 {
            assert!(c.change_carousel("masterhub", "K1", ["knob1", "knob0"][pass], &["A".to_string(), "B".to_string()]));
            assert!(!c.mappings.iter().any(|m| m.control == "knobpress1"), "pass {pass}: the press it moved to");
        }
    }

    /// A screen chosen for a carousel is a key's that is no way to a layer or a group's and no
    /// other carousel's screen or switch, and a switch chosen is no other carousel's screen; a key
    /// that is refused leaves the screen and the switch as they were. Twice.
    #[test]
    fn a_carousel_s_screen_is_no_way_and_no_other_s() {
        let (mut c, unread) = SurfaceConfig::parse(
            "carousel:masterhub:K1:knob0:on:A,B:show:P1:key1\ncarousel:masterhub:R1:roller0:off:A,B:switch:P1:key2\nready:A\nready:B\n\
             layerkey:P1:key3:A\nswapkey:P1:key4:A:B\nback:A:P1:key5\ngroup:g:P1:key6\n",
        );
        assert!(unread.is_empty(), "{unread:?}");
        let key = |k: &str| Some(("P1".to_string(), k.to_string()));
        for pass in 0..2 {
            for refused in ["key3", "key4", "key5", "key6"] {
                assert!(!c.set_carousel_display("R1", key(refused)), "pass {pass}: {refused} is a way");
            }
            assert!(!c.set_carousel_display("R1", key("key1")), "pass {pass}: the other carousel's screen");
            assert_eq!(c.carousel_of("R1").unwrap().display, None, "pass {pass}: as it was");
            assert!(!c.set_carousel_display("K1", key("key2")), "pass {pass}: the other carousel's switch");
            assert_eq!(c.carousel_of("K1").unwrap().display, key("key1"), "pass {pass}: as it was");
            assert!(!c.set_carousel_switch("R1", key("key1")), "pass {pass}: the other carousel's screen as a switch");
            assert_eq!(c.carousel_of("R1").unwrap().switch, key("key2"), "pass {pass}: as it was");
            assert!(c.set_carousel_display("R1", key("key7")), "pass {pass}: a free key");
            assert!(c.set_carousel_display("R1", None), "pass {pass}");
        }
    }

    /// Nothing that is a way goes on the key chosen to show a carousel, on or off: no layer, swap
    /// or back key and no group key, also not from a file. A function does not go on it while the
    /// carousel is on and shows there, and does while it is off. Twice.
    #[test]
    fn no_way_goes_on_a_carousel_s_screen() {
        let text = "carousel:masterhub:K1:knob0:on:A,B:show:P1:key1\nready:A\nready:B\n";
        let (mut c, unread) = SurfaceConfig::parse(text);
        assert!(unread.is_empty(), "{unread:?}");
        for pass in 0..2 {
            for on in [true, false] {
                c.set_carousel_on("K1", on);
                let at = format!("pass {pass} on={on}");
                assert!(!c.set_layer_key(None, "P1", "key1", "C"), "{at}: a layer key");
                assert!(!c.set_swap_key("P1", "key1", "A", "B"), "{at}: a swap key");
                assert!(!c.set_back_key("A", "P1", "key1"), "{at}: a back key");
                assert!(!c.set_group(None, "g", "P1", "key1"), "{at}: a group key");
                assert!(c.layer_keys.is_empty() && c.back_keys.is_empty() && c.groups.is_empty(), "{at}: nothing of them");
                assert_eq!(c.set_in(None, "masterhub", "P1", "key1", RadioFunction::BandUp), !on, "{at}: a function");
                assert!(c.set_layer_key(None, "P1", "key2", "C"), "{at}: on another key it goes");
                c.layer_keys.clear();
            }
            c.mappings.clear();
            c.set_carousel_on("K1", true);
            for line in ["layerkey:P1:key1:C", "swapkey:P1:key1:A:B", "back:A:P1:key1", "group:g:P1:key1"] {
                let (read, unread) = SurfaceConfig::parse(&format!("{text}{line}\n"));
                assert_eq!(unread, [line], "pass {pass}: from a file");
                assert!(read.carousel_of("K1").is_some(), "pass {pass}: {line}: the carousel stays");
            }
        }
    }

    /// The file by panel writes the carousels after every panel's lines: a carousel of one panel on
    /// a key of another that has a function on it, put there while the carousel was off, keeps that
    /// function when the file is read back, whichever panel comes first. Twice.
    #[test]
    fn a_carousel_line_comes_after_every_function_line() {
        let mut c = SurfaceConfig::default();
        assert!(c.set_carousel("masterhub", "K1", "knob0", &["A".to_string(), "B".to_string()]));
        c.set_carousel_on("K1", false);
        assert!(c.set_carousel_display("K1", Some(("S1".to_string(), "key1".to_string()))));
        assert!(c.set_in(None, crate::streonor::DEVICE, "S1", "key1", RadioFunction::BandUp));
        c.set_carousel_on("K1", true);
        let panel_of = |m: &str| Some(if m == "S1" { "S" } else { "M" }.to_string());
        for pass in 0..2 {
            for order in [["M", "S"], ["S", "M"]] {
                let text = c.to_text_by_panel(&order.map(String::from), &panel_of, &|p| p.to_string());
                let (back, unread) = SurfaceConfig::parse(&text);
                assert!(unread.is_empty(), "pass {pass} {order:?}: {unread:?}");
                assert_eq!(back, c, "pass {pass} {order:?}");
            }
        }
    }

    /// A key that is both the screen and the switch of one carousel is taken once. Twice.
    #[test]
    fn a_key_both_screen_and_switch_is_taken_once() {
        let (c, unread) = SurfaceConfig::parse("carousel:masterhub:R1:roller0:on:A,B:show:P1:key10:switch:P1:key10\nready:A\nready:B\n");
        assert!(unread.is_empty(), "{unread:?}");
        for pass in 0..2 {
            assert_eq!(c.taken_by_carousels(), [("P1".to_string(), "key10".to_string())], "pass {pass}");
        }
    }

    /// A carousel line refused for its screen takes nothing off the key chosen as its switch: the
    /// screen is weighed before the switch clears that key. The PTT on that key, in the base and in a
    /// layer, is still there, and there is no carousel. Twice, from what it wrote with the line put
    /// back.
    #[test]
    fn a_carousel_line_refused_for_its_screen_takes_nothing_off_its_switch() {
        let line = "carousel:masterhub:K1:knob0:on:A,B:show:P1:knob1:switch:P1:key4";
        let mut text = "ready:A\nready:B\nmasterhub:P1:key4:ptt\nin:A:masterhub:P1:key4:ptt\n".to_string();
        for pass in 0..2 {
            let (c, unread) = SurfaceConfig::parse(&format!("{text}{line}\n"));
            assert_eq!(unread, [line], "pass {pass}");
            assert!(c.carousel_of("K1").is_none(), "pass {pass}: no carousel");
            for layer in [None, Some("A")] {
                assert_eq!(c.slot("masterhub", "P1", "key4", layer), Some(Slot::Function(RadioFunction::Ptt)), "pass {pass} {layer:?}: its PTT stays");
            }
            text = c.to_text();
        }
    }

    /// The two antennas of the RF2K-S toggle key are kept in the file, in both ways of writing it;
    /// a file without them has the first two, and one antenna twice or an unknown one is not read.
    #[test]
    fn the_rf2k_antennas_of_the_toggle_are_kept() {
        assert_eq!(SurfaceConfig::parse("option:ptt_toggle:1\n").0.rf2k_antennas, (1, 2), "an older file");
        for (pair, line) in [((1, 2), None), ((3, 5), Some("option:rf2k_antennas:3:ext\n")), ((2, 1), Some("option:rf2k_antennas:2:1\n"))] {
            let c = SurfaceConfig { rf2k_antennas: pair, ..Default::default() };
            for text in [c.to_text(), c.to_text_by_panel(&[], &|_| None, &|p| p.to_string())] {
                assert_eq!(text.lines().find(|l| l.contains("rf2k")).map(|l| format!("{l}\n")).as_deref(), line);
                let (back, unread) = SurfaceConfig::parse(&text);
                assert!(unread.is_empty(), "{unread:?}");
                assert_eq!(back.rf2k_antennas, pair);
            }
        }
        for bad in ["option:rf2k_antennas:2:2", "option:rf2k_antennas:0:1", "option:rf2k_antennas:1:6", "option:rf2k_antennas:1:5"] {
            let (c, unread) = SurfaceConfig::parse(bad);
            assert_eq!((c.rf2k_antennas, unread.as_slice()), ((1, 2), [bad.to_string()].as_slice()), "{bad}");
        }
    }

    /// A carousel on a MasterHub's small knob, its dial, a roller, and an S6's knob: each line
    /// read and written back the same, twice, an N4's as before to the byte; a small knob and a
    /// roller show on the key chosen, the dial on its own screen; the dial and a knob are switched
    /// by their press, a roller by its key, which loses what was on it in every layer - a PTT
    /// too; while on, the screen chosen does nothing of its own and the knob turns the carousel,
    /// and while off both are their own again.
    #[test]
    fn a_carousel_on_a_masterhub_or_an_s6_shows_and_switches_where_chosen() {
        let n4 = "carousel:n4pro:N4:knob3:off:L,M:base\n";
        let text = "masterhub:P1:key1:mode_usb\nmasterhub:P1:key2:ptt\nin:A:masterhub:P1:key2:mode_lsb\nmasterhub:K1:knob0:vfo_a_volume\n\
                    carousel:masterhub:K1:knob0:on:A,B:show:P1:key1\ncarousel:masterhub:D1:dial:off:A,B:base\n\
                    carousel:masterhub:R1:roller1:on:A,B:show:P1:key3:switch:P1:key2\ncarousel:streonor:S6:knob2:on:A:show:S6:key5\n";
        let (c, unread) = SurfaceConfig::parse(&format!("{text}{n4}"));
        assert!(unread.is_empty(), "{unread:?}");
        let mut c = c;
        for pass in 0..2 {
            let back = SurfaceConfig::parse(&c.to_text()).0;
            assert_eq!(back, c, "pass {pass}: written and read back the same");
            c = back;
        }
        let out = c.to_text();
        for line in ["carousel:masterhub:K1:knob0:on:A,B:show:P1:key1\n", "carousel:masterhub:D1:dial:off:A,B:base\n", "carousel:masterhub:R1:roller1:on:A,B:show:P1:key3:switch:P1:key2\n", "carousel:streonor:S6:knob2:on:A:show:S6:key5\n", n4] {
            assert!(out.contains(line), "{line} in {out}");
        }
        let at = |m: &str| c.carousel_of(m).unwrap();
        assert_eq!(at("K1").shown_on(), Some(("P1".to_string(), "key1".to_string())));
        assert_eq!(at("D1").shown_on(), Some(("D1".to_string(), "dial".to_string())));
        assert_eq!(at("N4").shown_on(), Some(("N4".to_string(), "strip3".to_string())), "an N4's zone as before");
        // Without a screen chosen a small knob and an S6's knob have none of their own.
        for (device, module, knob) in [("masterhub", "K2", "knob1"), ("streonor", "S7", "knob0")] {
            let mut own = c.clone();
            assert!(own.set_carousel(device, module, knob, &["A".to_string()]));
            assert_eq!(own.carousel_of(module).unwrap().shown_on(), None, "{module}");
        }
        assert_eq!(at("K1").switched_by(), Some(("K1".to_string(), "knobpress0".to_string())));
        assert_eq!(at("D1").switched_by(), Some(("D1".to_string(), "dialpress".to_string())));
        assert_eq!(at("R1").switched_by(), Some(("P1".to_string(), "key2".to_string())));
        // The roller's key lost its PTT and its layer's function.
        assert!(!out.contains("P1:key2:ptt") && !out.contains("in:A:masterhub:P1:key2"), "{out}");
        assert!(c.set_in(None, "masterhub", "P1", "key2", RadioFunction::Ptt) == false, "nothing goes on a carousel's key");
        let g = GroupsOn::default();
        let dev = "masterhub";
        for pass in 0..2 {
            // The roller's key switches it, on the press only, from another module.
            assert_eq!(c.act(dev, "P1", "key2", Some(true), Some("A"), false, false, &g), Act::CarouselSwitch, "pass {pass}");
            assert_eq!(c.act(dev, "P1", "key2", Some(false), Some("A"), false, false, &g), Act::Nothing, "pass {pass}: not its release");
            assert_eq!(c.carousel_switched_by("P1", "key2").map(|c| c.module.as_str()), Some("R1"));
            assert_eq!(c.act(dev, "R1", "roller1", None, Some("A"), false, false, &g), Act::CarouselTurn, "pass {pass}");
            // The dial's press and a knob's.
            assert_eq!(c.act(dev, "D1", "dialpress", Some(true), None, false, false, &g), Act::CarouselSwitch);
            assert_eq!(c.act(dev, "K1", "knobpress0", Some(true), None, false, false, &g), Act::CarouselSwitch);
            // While on, the key chosen to show it does nothing of its own; the knob turns it.
            assert_eq!(c.slot(dev, "P1", "key1", None), None, "pass {pass}: the key showing it");
            assert_eq!(c.act(dev, "K1", "knob0", None, None, false, false, &g), Act::CarouselTurn);
            // While off, both their own again.
            c.set_carousel_on("K1", false);
            assert_eq!(c.slot(dev, "P1", "key1", None), Some(Slot::Function(RadioFunction::ModeUsb)), "pass {pass}: off");
            assert_eq!(c.act(dev, "K1", "knob0", None, None, false, false, &g), Act::Run(RadioFunction::VfoAVolume));
            c.set_carousel_on("K1", true);
        }
        // A key that switches one carousel cannot switch another, nor be a knob, nor a way to a
        // layer: that stays, and the carousel keeps its own.
        assert!(!c.set_carousel_switch("K1", Some(("P1".to_string(), "key2".to_string()))));
        assert!(!c.set_carousel_switch("S6", Some(("S6".to_string(), "knob2".to_string()))));
        assert!(c.set_layer_key(None, "P1", "key4", "A"));
        assert!(!c.set_carousel_switch("K1", Some(("P1".to_string(), "key4".to_string()))), "a layer key");
        assert!(c.to_text().contains("layerkey:P1:key4:A"), "{}", c.to_text());
        assert_eq!(c.carousel_of("K1").unwrap().switched_by(), Some(("K1".to_string(), "knobpress0".to_string())));
        // Changed as the tab does (another order): the screen and key chosen stay, twice.
        for (pass, list) in [["B", "A"], ["A", "B"]].into_iter().enumerate() {
            let list: Vec<String> = list.iter().map(|l| l.to_string()).collect();
            assert!(c.change_carousel("masterhub", "R1", "roller1", &list), "pass {pass}");
            let r = c.carousel_of("R1").unwrap();
            assert_eq!((r.display.clone(), r.switch.clone()), (Some(("P1".to_string(), "key3".to_string())), Some(("P1".to_string(), "key2".to_string()))), "pass {pass}");
        }
        assert!(c.set_carousel_switch("R1", None) && c.carousel_of("R1").unwrap().switched_by().is_none(), "a roller without its key has none");
    }

    /// A carousel: its line read and written back the same, twice; refused on another knob or
    /// device, with an empty list or a layer twice, and with a screen or switch that is no key or
    /// out of their order; its press switches it, also while it is off,
    /// and its knob turns through the list, up to the last and back to the first and no further,
    /// only while it is on.
    #[test]
    fn a_carousel_turns_through_its_layers() {
        let text = "carousel:n4pro:N4:knob0:on:A,B/C,D\nin:A:n4pro:N4:key0:mode_lsb\nn4pro:N4:knob0:vfo_a_volume\n";
        let (c, unread) = SurfaceConfig::parse(text);
        assert!(unread.is_empty(), "{unread:?}");
        let mut c = c;
        for pass in 0..2 {
            let back = SurfaceConfig::parse(&c.to_text()).0;
            assert_eq!(back, c, "pass {pass}: written and read back the same");
            c = back;
        }
        assert!(c.to_text().contains("carousel:n4pro:N4:knob0:on:A,B/C,D\n"), "{}", c.to_text());
        assert!(c.layers().contains(&"D".to_string()), "a layer only in a carousel is a layer");
        for bad in [
            "carousel:n4pro:N4:knob1:on:A,B",
            "carousel:masterhub:K1:knobpress0:on:A,B",
            "carousel:streonor:S6:knob3:on:A,B",
            "carousel:masterhub:K1:knob0:on:A,B:show:P1",
            "carousel:masterhub:K1:knob0:on:A,B:show:P1:knobpress0",
            "carousel:masterhub:R1:roller0:on:A,B:switch:P1:roller1",
            "carousel:masterhub:K1:knob0:on:A,B:switch:P1:key2:show:P1:key1",
            "carousel:masterhub:K1:knob0:on:A,B:show:P1:key1:show:P1:key2",
            "carousel:n4pro:N4:knob0:on:",
            "carousel:n4pro:N4:knob0:on:A,A",
            "carousel:n4pro:N4:knob0:half:A,B",
            "carousel:n4pro:N4:knob0:on:A,b c",
            "carousel:n4pro:N4:knob0:on:A,B:basis",
            "carousel:n4pro:N4:knob0:on:A,B:base:base",
        ] {
            let (c, unread) = SurfaceConfig::parse(bad);
            assert!(c.carousels.is_empty() && unread == [bad.to_string()], "{bad}");
        }
        let dev = "n4pro";
        for pass in 0..2 {
            // On: the knob turns the carousel in every layer, both ways, and stops at its ends.
            assert_eq!(c.act(dev, "N4", "knob0", None, None, false, false, &GroupsOn::default()), Act::CarouselTurn, "pass {pass}");
            assert_eq!(c.act(dev, "N4", "knob0", None, Some("B/C"), true, false, &GroupsOn::default()), Act::CarouselTurn, "while one is set up");
            assert_eq!(c.carousel_next("N4", Some("A"), 1), Some(Some("B/C".to_string())));
            assert_eq!(c.carousel_next("N4", Some("D"), 1), None, "at the last, no further");
            assert_eq!(c.carousel_next("N4", Some("A"), -1), None, "at the first, no further");
            assert_eq!(c.carousel_next("N4", Some("A"), 2), Some(Some("D".to_string())));
            assert_eq!(c.carousel_next("N4", Some("B/C"), 5), Some(Some("D".to_string())), "a fast turn stops at the last");
            assert_eq!(c.carousel_next("N4", Some("D"), -5), Some(Some("A".to_string())), "and back at the first");
            assert_eq!(c.carousel_next("N4", Some("D"), -1), Some(Some("B/C".to_string())));
            assert_eq!(c.carousel_next("N4", Some("B/C/E"), 1), Some(Some("D".to_string())), "from under one in the list");
            assert_eq!(c.carousel_next("N4", Some("B"), 1), Some(Some("A".to_string())), "from one not in it: the first");
            assert_eq!(c.carousel_next("N4", None, -1), Some(Some("A".to_string())), "from the base, either way: the first");
            assert_eq!(c.carousel_next("N4", Some("A"), 0), None);
            assert_eq!(c.carousel_next("N5", Some("A"), 1), None, "another module has none");
            // The press switches it; a release or a turn of another knob does nothing of it.
            assert_eq!(c.act(dev, "N4", "knobpress0", Some(true), Some("A"), false, false, &GroupsOn::default()), Act::CarouselSwitch);
            assert_eq!(c.act(dev, "N4", "knobpress0", Some(false), Some("A"), false, false, &GroupsOn::default()), Act::Nothing);
            assert!(!c.switch_carousel("N4"), "off now");
            // Off: the knob does what it does, the press still switches, the carousel does not turn.
            assert_eq!(c.act(dev, "N4", "knob0", None, None, false, false, &GroupsOn::default()), Act::Run(RadioFunction::VfoAVolume));
            assert_eq!(c.act(dev, "N4", "knobpress0", Some(true), None, false, false, &GroupsOn::default()), Act::CarouselSwitch);
            assert_eq!(c.carousel_next("N4", Some("A"), 1), None);
            assert!(c.to_text().contains("carousel:n4pro:N4:knob0:off:A,B/C,D\n"), "kept off in the file");
            assert!(c.switch_carousel("N4"), "on again");
        }
        // With the base as its place 0: the base is a stop before the first, kept in the file and
        // through a new layer; a turn from a layer it does not reach goes from the base.
        c.set_carousel_base("N4", true);
        for pass in 0..2 {
            let back = SurfaceConfig::parse(&c.to_text()).0;
            assert_eq!(back, c, "pass {pass}: with the base, written and read back the same");
            c = back;
            assert!(c.to_text().contains("carousel:n4pro:N4:knob0:on:A,B/C,D:base\n"), "{}", c.to_text());
            assert_eq!(c.carousel_next("N4", None, 1), Some(Some("A".to_string())), "pass {pass}: from the base, the first layer");
            assert_eq!(c.carousel_next("N4", Some("A"), -1), Some(None), "pass {pass}: back to the base");
            assert_eq!(c.carousel_next("N4", None, -1), None, "pass {pass}: at the base, no further");
            assert_eq!(c.carousel_next("N4", Some("D"), -9), Some(None), "pass {pass}: a fast turn stops at the base");
            assert_eq!(c.carousel_next("N4", Some("B"), 1), Some(Some("A".to_string())), "pass {pass}: from one not in it, as from the base");
            assert_eq!(c.carousel_next("N4", Some("B/C/E"), 1), Some(Some("D".to_string())));
            assert_eq!(c.carousel_of("N4").and_then(|k| k.stop_of(Some("D"))), Some(3));
        }
        // Changed as the tab does (other order, another knob): off and the base are kept, twice.
        assert!(!c.switch_carousel("N4"));
        for (pass, (knob, list)) in [("knob3", ["D", "A", "B/C"]), ("knob0", ["A", "B/C", "D"])].into_iter().enumerate() {
            let list: Vec<String> = list.iter().map(|l| l.to_string()).collect();
            assert!(c.change_carousel("n4pro", "N4", knob, &list), "pass {pass}");
            assert_eq!(c.carousel_of("N4").map(|k| (k.knob.as_str(), k.layers.clone(), k.on, k.with_base)), Some((knob, list.clone(), false, true)), "pass {pass}");
        }
        assert!(c.switch_carousel("N4"));
        c.set_carousel_base("N4", false);
        assert_eq!(c.carousel_next("N4", Some("A"), -1), None, "without the base, the first is the end");
        // Nothing can be learned on its press; the knob takes a function, for while it is off.
        assert!(!c.set_in(None, dev, "N4", "knobpress0", RadioFunction::NrToggle));
        assert!(c.set_in(Some("A"), dev, "N4", "knob0", RadioFunction::VfoBVolume));
        // A layer renamed or taken away goes with it; with none left the carousel goes.
        assert_eq!(c.rename_layer("B/C", "E", &all).as_deref(), Some("B/E"));
        assert_eq!(c.rename_layer("A", "F", &all).as_deref(), Some("F"));
        assert_eq!(c.carousel_of("N4").unwrap().layers, ["F", "B/E", "D"]);
        assert!(c.remove_layer("F", &all));
        assert_eq!(c.carousel_of("N4").unwrap().layers, ["B/E", "D"]);
        assert!(c.remove_layer("B/E", &all) && c.remove_layer("D", &all));
        assert!(c.carousel_of("N4").is_none(), "with no layer left");
        // A new carousel takes a function off its press, not off its knob.
        let mut c = SurfaceConfig::parse("n4pro:N4:knobpress3:nr_toggle\nn4pro:N4:knob3:vfo_a_volume\n").0;
        assert!(c.set_carousel(dev, "N4", "knob3", &["A".to_string()]));
        assert_eq!(c.function_of(dev, "N4", "knobpress3", None), None);
        assert!(c.switch_carousel("N4") == false && c.function_of(dev, "N4", "knob3", None) == Some(RadioFunction::VfoAVolume));
    }

    /// The press of a carousel's knob takes no key: a layer, back, swap or group key is refused on
    /// it, and a carousel put on a knob takes every key off its press, in every layer, as it does a
    /// function. Read in the lines themselves, not through `function_of`, which answers for the
    /// carousel first. Twice.
    #[test]
    fn a_carousel_press_takes_no_key() {
        let dev = "n4pro";
        let keys = "layerkey:N4:knobpress0:A\nlayerkey:N4:key2:K\nback:K:N4:knobpress0\nlayerkey:N4:key3:M\nin:M:group:G:N4:knobpress0\nin:L:n4pro:N4:knobpress0:nr_toggle\nlayerkey:N4:key1:B\n";
        let (mut c, unread) = SurfaceConfig::parse(keys);
        assert!(unread.is_empty(), "{unread:?}");
        let on_press = |c: &SurfaceConfig| {
            c.layer_keys.iter().filter(|k| k.module == "N4" && k.control == "knobpress0").count()
                + c.back_keys.iter().filter(|b| b.module == "N4" && b.control == "knobpress0").count()
                + c.groups.iter().flat_map(|g| &g.keys).filter(|k| k.module == "N4" && k.control == "knobpress0").count()
                + c.mappings.iter().filter(|m| m.module == "N4" && m.control == "knobpress0").count()
        };
        assert_eq!(on_press(&c), 4, "the keys are there before the carousel: {}", c.to_text());
        assert!(c.set_carousel(dev, "N4", "knob0", &["A".to_string(), "B".to_string()]));
        assert_eq!(on_press(&c), 0, "the carousel took them all off its press: {}", c.to_text());
        assert!(c.layer_keys.iter().any(|k| k.control == "key1"), "a key elsewhere stays");
        // A swap key on it goes too.
        let mut swap = SurfaceConfig::parse("swapkey:N4:knobpress0:P:Q\n").0;
        assert_eq!(swap.layer_keys.len(), 1);
        assert!(swap.set_carousel(dev, "N4", "knob0", &["P".to_string()]));
        assert!(swap.layer_keys.is_empty(), "{}", swap.to_text());
        for pass in 0..2 {
            assert!(!c.set_layer_key(None, "N4", "knobpress0", "C"), "pass {pass}: no layer key");
            assert!(!c.set_back_key("K", "N4", "knobpress0"), "pass {pass}: no back key");
            assert!(!c.set_swap_key("N4", "knobpress0", "P", "Q"), "pass {pass}: no swap key");
            assert!(!c.set_group(Some("M"), "G", "N4", "knobpress0"), "pass {pass}: no group key");
            assert_eq!(on_press(&c), 0, "pass {pass}");
            // The other knob's press is free, and so is this knob's press on another module.
            assert!(c.set_layer_key(None, "N4", "knobpress3", "C"), "pass {pass}");
            assert!(c.set_layer_key(None, "N5", "knobpress0", "D"), "pass {pass}");
        }
    }

    /// A new layer goes straight into a carousel: last in the list of the knob's carousel, or as
    /// the first layer of a carousel the module does not have yet; a carousel that is off stays
    /// off. Refused for a layer already in it and on the module's other knob. Twice in a row.
    #[test]
    fn a_new_layer_goes_last_in_the_carousel() {
        let dev = "n4pro";
        let mut c = SurfaceConfig::default();
        assert!(c.add_to_carousel(dev, "N4", "knob3", "A"), "the first layer makes the carousel");
        assert_eq!(c.carousel_of("N4").map(|c| (c.knob.as_str(), c.layers.clone(), c.on)), Some(("knob3", vec!["A".to_string()], true)));
        assert!(c.add_to_carousel(dev, "N4", "knob3", "B"));
        assert!(c.add_to_carousel(dev, "N4", "knob3", "B/C"), "a layer under another one");
        assert!(!c.add_to_carousel(dev, "N4", "knob3", "A"), "one already in it");
        assert!(!c.add_to_carousel(dev, "N4", "knob0", "D"), "the module's other knob");
        assert!(!c.add_to_carousel(dev, "N4", "knob1", "D"), "a knob a carousel cannot be on");
        assert!(!c.switch_carousel("N4"), "off");
        c.set_carousel_base("N4", true);
        assert!(c.add_to_carousel(dev, "N4", "knob3", "D"));
        assert_eq!(c.carousel_of("N4").map(|c| (c.layers.clone(), c.on, c.with_base)), Some((vec!["A".to_string(), "B".to_string(), "B/C".to_string(), "D".to_string()], false, true)), "last, still off, the base kept");
        let back = SurfaceConfig::parse(&c.to_text()).0;
        assert_eq!(back, c, "written and read back the same");
    }

    /// One answer for "does a carousel reach this layer" and one for "where is this layer in it":
    /// the first layer of a layer in the list, and every layer under it, is of the carousel's
    /// panel; the place is that of the deepest layer of the chain in the list.
    #[test]
    fn a_carousel_reaches_a_layer_and_has_one_place_for_it() {
        let mut c = SurfaceConfig::default();
        assert!(c.set_carousel("n4pro", "N4", "knob0", &["A".to_string(), "A/B".to_string(), "C/D".to_string()]));
        let car = c.carousel_of("N4").cloned().unwrap();
        for (layer, reaches) in [("A", true), ("A/B", true), ("A/B/E", true), ("C", true), ("C/D", true), ("C/F", true), ("E", false)] {
            assert_eq!(car.reaches(layer), reaches, "{layer}");
        }
        for (active, at) in [(Some("A"), Some(0)), (Some("A/B"), Some(1)), (Some("A/B/E"), Some(1)), (Some("A/X"), Some(0)), (Some("C/D"), Some(2)), (Some("C"), None), (None, None)] {
            assert_eq!(car.position_of(active), at, "{active:?}");
        }
    }

    /// What a meter's screen shows: per layer, module and control, read and written back the same
    /// twice; a layer without a choice of its own takes the nearest above it; an unknown kind is
    /// refused; and it goes with its layer when that is renamed or taken away.
    #[test]
    fn a_meter_view_is_kept_per_layer() {
        let text = "n4pro:N4:strip1:rx1_meter\nview:N4:strip1:spectrum\nlayerkey:N4:key0:A\nin:A/B:view:N4:strip1:both\nin:A:view:N4:strip1:waterfall\nin:A:view:N4:key3:waterfall\n";
        let (mut c, unread) = SurfaceConfig::parse(text);
        assert!(unread.is_empty(), "{unread:?}");
        for pass in 0..2 {
            let back = SurfaceConfig::parse(&c.to_text()).0;
            assert_eq!(back, c, "pass {pass}");
            c = back;
        }
        assert_eq!(
            [c.view_of("N4", "strip1", None), c.view_of("N4", "strip1", Some("A/B")), c.view_of("N4", "strip1", Some("A")), c.view_of("N4", "key3", Some("A/B")), c.view_of("N4", "key3", None), c.view_of("N5", "strip1", None)],
            [Some(View::Spectrum), Some(View::Both), Some(View::Waterfall), Some(View::Waterfall), None, None]
        );
        assert_eq!(c.view_of("N4", "strip1", Some("A/C")), Some(View::Waterfall), "the nearest above, not the base");
        for view in View::ALL {
            assert_eq!(View::of_tag(view.tag()), Some(view));
        }
        assert_eq!(SurfaceConfig::parse("view:N4:key0:meter\nin:A:view:N4:key0:\n").1, ["view:N4:key0:meter", "in:A:view:N4:key0:"], "an unknown kind");
        // Two lines for one control and layer: the last, as a press would have left it.
        let twice = SurfaceConfig::parse("view:N4:key0:spectrum\nview:N4:key0:waterfall\nin:A:view:N4:key0:both\nin:A:view:N4:key0:smeter\n").0;
        assert_eq!((twice.view_of("N4", "key0", None), twice.view_of("N4", "key0", Some("A")), twice.views.len()), (Some(View::Waterfall), Some(View::SMeter), 2));
        c.set_view(Some("A"), "N4", "key3", View::SMeter);
        assert_eq!(c.view_of("N4", "key3", Some("A")), Some(View::SMeter), "one view per layer and control");
        assert_eq!(c.views.iter().filter(|v| v.control == "key3").count(), 1);
        assert_eq!(c.rename_layer("A", "C", &all).as_deref(), Some("C"));
        assert_eq!(c.view_of("N4", "strip1", Some("C/B")), Some(View::Both));
        assert!(c.remove_layer("C", &all));
        assert_eq!(c.views, [ViewChoice { layer: None, module: "N4".into(), control: "strip1".into(), view: View::Spectrum }]);
    }

    /// A strip of one picture from before the meters becomes an RX1 meter showing the same, on the
    /// first zone that is free in that layer and not under its carousel; with no zone free the line
    /// is kept unread. Saved it is a meter, and read back the same twice.
    #[test]
    fn an_old_wide_strip_becomes_an_rx1_meter() {
        let text = "n4pro:N4:strip1:rx1_audio\ncarousel:n4pro:N4:knob0:on:A\nwide:N4:waterfall\nlayerkey:N4:strip2:A\nin:A:wide:N4:meter\n";
        let (mut c, unread) = SurfaceConfig::parse(text);
        assert!(unread.is_empty(), "{unread:?}");
        // The base: strip0 is under the carousel, strip1 has its own; strip2 is free in the base (its
        // layer key is of the base, so it is taken), strip3 then.
        assert_eq!(c.function_of(crate::n4pro::DEVICE, "N4", "strip3", None), Some(RadioFunction::Rx1Meter));
        assert_eq!(c.view_of("N4", "strip3", None), Some(View::Waterfall));
        // Layer A: strip0 is under the carousel, strip1 takes the base's mapping, not one of A's own.
        assert_eq!(c.mappings.iter().find(|m| m.layer.as_deref() == Some("A")).map(|m| (m.control.as_str(), m.function)), Some(("strip1", RadioFunction::Rx1Meter)));
        assert_eq!(c.view_of("N4", "strip1", Some("A")), Some(View::SMeter));
        for pass in 0..2 {
            let back = SurfaceConfig::parse(&c.to_text()).0;
            assert_eq!(back, c, "pass {pass}");
            assert!(!c.to_text().contains("wide"), "pass {pass}");
            c = back;
        }
        let full = "n4pro:N4:strip0:rx1_audio\nn4pro:N4:strip1:rx1_audio\nn4pro:N4:strip2:rx1_audio\nn4pro:N4:strip3:rx1_audio\nwide:N4:spectrum\n";
        let (c, unread) = SurfaceConfig::parse(full);
        assert_eq!(unread, ["wide:N4:spectrum"]);
        assert!(c.views.is_empty());
    }

    /// The zone an old wide strip becomes a meter on does nothing in that layer: not a group's key
    /// (the group would go), not a zone a layer keeps from the base (the meter would come there too),
    /// not the way back of the layer, not a group member's screen (that zone is its member's while
    /// the group is on). Each file read twice from
    /// its old text, and its new text read back the same.
    #[test]
    fn an_old_wide_strip_takes_a_zone_that_does_nothing() {
        let group = "group:Vol:N4:strip0\nmember:Vol:K1:knob0:N4:key5:rx1_volume\nwide:N4:meter\n";
        let keep = "n4pro:N4:strip0:rx1_audio\nlayerkey:N4:key4:A\nready:A\nin:A:keep:N4:strip0\nin:A:keep:N4:strip1\nwide:N4:meter\n";
        let back = "layerkey:N4:key4:A\nready:A\nback:A:N4:strip0\nin:A:wide:N4:meter\n";
        let member = "group:Vol:P1:key1\nmember:Vol:K1:knob0:N4:strip0:rx1_volume\nwide:N4:meter\n";
        let meter_at = |c: &SurfaceConfig, layer: Option<&str>| {
            c.mappings.iter().filter(|m| m.function == RadioFunction::Rx1Meter && m.layer.as_deref() == layer).map(|m| m.control.clone()).collect::<Vec<_>>()
        };
        for pass in 0..2 {
            let (c, unread) = SurfaceConfig::parse(group);
            assert!(unread.is_empty(), "pass {pass}: {unread:?}");
            assert_eq!((c.groups.len(), meter_at(&c, None)), (1, vec!["strip1".to_string()]), "pass {pass}: the group kept");
            let (c, _) = SurfaceConfig::parse(keep);
            assert_eq!(meter_at(&c, None), ["strip2"], "pass {pass}: not on a zone layer A keeps");
            assert_eq!(c.function_of(crate::n4pro::DEVICE, "N4", "strip0", Some("A")), Some(RadioFunction::Rx1Audio), "pass {pass}: A as it was");
            assert_eq!(c.function_of(crate::n4pro::DEVICE, "N4", "strip1", Some("A")), None, "pass {pass}: and no meter in A");
            // A layer under a name no line names keeps from the base too.
            let (c, _) = SurfaceConfig::parse("n4pro:N4:strip1:rx1_audio\ncarousel:n4pro:N4:knob0:on:A/B\nready:A/B\nin:A/B:keep:N4:strip2\nwide:N4:meter\n");
            for c in [c.clone(), SurfaceConfig::parse(&c.to_text()).0] {
                assert_eq!(meter_at(&c, None), ["strip3"], "pass {pass}: not on a zone A/B keeps");
            }
            // An emptied zone below is no zone kept: the meter may go there.
            let (c, _) = SurfaceConfig::parse("n4pro:N4:strip1:rx1_audio\ncarousel:n4pro:N4:knob0:on:A/B\nready:A/B\nin:A/B:empty:N4:strip2\nwide:N4:meter\n");
            assert_eq!(meter_at(&c, None), ["strip2"], "pass {pass}: an emptied zone is free");
            let (c, unread) = SurfaceConfig::parse(back);
            assert!(unread.is_empty(), "pass {pass}: {unread:?}");
            assert_eq!(meter_at(&c, Some("A")), ["strip1"], "pass {pass}: past the way back");
            let (c, unread) = SurfaceConfig::parse(member);
            assert!(unread.is_empty(), "pass {pass}: {unread:?}");
            assert_eq!(meter_at(&c, None), ["strip1"], "pass {pass}: past a member's screen");
            for text in [group, keep, back, member] {
                let c = SurfaceConfig::parse(text).0;
                assert_eq!(SurfaceConfig::parse(&c.to_text()).0, c, "pass {pass}: read back the same");
            }
        }
    }

    /// A meter goes only where its screen is reached by a press: a key, a zone of the strip, the
    /// dial's press; not a knob, not the dial's turn.
    #[test]
    fn a_meter_needs_a_screen_a_press_reaches() {
        let mut c = SurfaceConfig::default();
        for (control, takes) in [("key0", true), ("strip2", true), ("dialpress", true), ("knob0", false), ("dial", false), ("knob0press", false)] {
            let device = if control.starts_with("dial") { crate::masterhub::DEVICE } else { crate::n4pro::DEVICE };
            assert_eq!(c.set_in(None, device, "M", control, RadioFunction::Vrx2Meter), takes, "{control}");
            assert_eq!(carries_a_meter(control), takes, "{control}");
        }
    }
}
