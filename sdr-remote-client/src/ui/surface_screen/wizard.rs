// SPDX-License-Identifier: GPL-2.0-or-later
//! The carousel wizard of the drawing: a carousel added or changed one question at a time, with the
//! drawing lighting up what the question takes. A Layer carousel (a knob, the dial or a roller
//! turns through layers) and a Swipe carousel (the knobs of an N4 Pro swipe through more places).
//! Nothing goes into the panel file before Done, and then all of it at once, through the question
//! a change asks when it would take a layer its last way in (`surface_window_cut`). Cancel, Escape and
//! closing the window leave the file as it was.

use egui::RichText;
use sdr_remote_logic::panel_look::PanelView;
use sdr_remote_surface::mapping::SurfaceConfig;
use sdr_remote_surface::masterhub::Module;
use sdr_remote_surface::{n4pro, RadioFunction};

use super::super::SdrRemoteApp;
use super::WindowCut;

/// What the wizard makes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(in crate::ui) enum WizardKind {
    /// A knob, the dial or a roller turns through layers.
    Layers,
    /// The knobs of an N4 Pro swipe through more places than four.
    Swipe,
}

/// A question of the wizard.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(in crate::ui) enum WizardStep {
    /// Layer or Swipe carousel: only on a panel with an N4 Pro.
    Kind,
    /// The knob, dial or roller a Layer carousel turns with.
    Knob,
    /// Its layers, in their order, and the base as its first stop or not.
    Layers,
    /// Where it shows: its own screen, or a key.
    Show,
    /// What switches it: its own press, or a key.
    Switch,
    /// The N4 Pro and the layer of a swipe list.
    SwipeLayer,
    /// Which knobs keep their place, and which swipe.
    SwipeKnobs,
    /// The places past the four knobs, each with its function.
    SwipePlaces,
    /// What it will be, and Done.
    Done,
}

/// A function to go on a place of a swipe list, on its zone or (a press, where it fits) on the
/// knob's press (`mapping::new_place_part`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(in crate::ui) struct NewPlace {
    pub f: RadioFunction,
    pub on_the_knob: bool,
}

impl NewPlace {
    pub fn of(f: RadioFunction) -> Self {
        NewPlace { f, on_the_knob: false }
    }
}

/// The answers of the places step a list of functions to choose from was worked out for.
type OfferKey = (Option<String>, Option<String>, Vec<usize>, Vec<NewPlace>, Vec<(usize, NewPlace)>, Vec<usize>, Option<usize>);

/// The wizard while it runs, for one panel (the shown one when it started).
#[derive(Debug, Clone, PartialEq)]
pub(in crate::ui) struct CarouselWizard {
    pub panel: String,
    /// The module whose carousel is changed; `None` while one is added.
    pub changing: Option<String>,
    pub kind: WizardKind,
    pub step: WizardStep,
    /// The module and knob of a Layer carousel, or the N4 Pro of a swipe list (`knob` unused).
    pub module: Option<String>,
    pub knob: Option<String>,
    pub layers: Vec<String>,
    pub with_base: bool,
    /// A new layer's name being typed.
    pub new_layer: String,
    /// The screen and the key chosen: `None` its own.
    pub display: Option<(String, String)>,
    pub switch: Option<(String, String)>,
    /// A key is being clicked for `Show` or `Switch`.
    pub picking: bool,
    /// The layer of a swipe list (`None` the base).
    pub layer: Option<String>,
    /// The places of the swipe list taken away, by their number (`SwipeList::places`), so a list
    /// changed meanwhile takes none away that was not struck through.
    pub removed: Vec<usize>,
    /// The functions to go on new places, in their order.
    pub added: Vec<NewPlace>,
    /// A function chosen for one of the four knobs (places 0 to 3), by its place.
    pub on_knobs: Vec<(usize, NewPlace)>,
    /// Places whose press a carousel's knob going with the list makes dead, to go to their zone
    /// (`SurfaceConfig::press_to_the_strip`), by their number.
    pub to_strip: Vec<usize>,
    /// The knob (place 0 to 3) the function list chooses for; `None` a new place.
    pub target: Option<usize>,
    /// The functions the list offers, for the answers they were worked out for: only those that
    /// would go where they are chosen for, worked out once per change and not per frame.
    pub offer: Option<(OfferKey, Vec<RadioFunction>)>,
    /// The text a function is searched by.
    pub search: String,
    /// Why the last click or step was refused.
    pub note: String,
}

impl CarouselWizard {
    /// The answers of the places step go: another N4 Pro or layer has other places.
    fn clear_places(&mut self) {
        self.removed.clear();
        self.added.clear();
        self.on_knobs.clear();
        self.to_strip.clear();
        self.target = None;
        self.offer = None;
    }

    fn offer_key(&self) -> OfferKey {
        (self.module.clone(), self.layer.clone(), self.removed.clone(), self.added.clone(), self.on_knobs.clone(), self.to_strip.clone(), self.target)
    }

    /// The answers with `f` chosen where the function list chooses (`target`): on that knob, else
    /// on a new place.
    fn with_chosen(&self, f: RadioFunction) -> CarouselWizard {
        let mut tried = self.clone();
        match self.target {
            Some(n) => {
                tried.on_knobs.retain(|(k, _)| *k != n);
                tried.on_knobs.push((n, NewPlace::of(f)));
            }
            None => tried.added.push(NewPlace::of(f)),
        }
        tried
    }

    /// The questions in their order, for a panel with an N4 Pro or without, and while changing.
    pub fn steps(&self, has_n4: bool) -> Vec<WizardStep> {
        let kind = (has_n4 && self.changing.is_none()).then_some(WizardStep::Kind);
        let rest: &[WizardStep] = match self.kind {
            WizardKind::Layers => &[WizardStep::Knob, WizardStep::Layers, WizardStep::Show, WizardStep::Switch, WizardStep::Done],
            WizardKind::Swipe => &[WizardStep::SwipeLayer, WizardStep::SwipeKnobs, WizardStep::SwipePlaces, WizardStep::Done],
        };
        kind.into_iter().chain(rest.iter().copied()).collect()
    }
}

/// The carousel of a wizard put in `config` as it will be after the question `upto` (a Layer
/// carousel): its screen from `Show` on, its switch from `Switch` on. `Err` with the note of what
/// is missing or refused.
pub(in crate::ui) fn with_carousel(config: &SurfaceConfig, device: &str, w: &CarouselWizard, upto: WizardStep) -> Result<SurfaceConfig, &'static str> {
    let (Some(module), Some(knob)) = (w.module.as_deref(), w.knob.as_deref()) else { return Err("screen_wizard_no_knob") };
    let mut after = config.clone();
    if w.layers.is_empty() {
        return Err("screen_wizard_no_layers");
    }
    let put = if config.carousel_of(module).is_some() { after.change_carousel(device, module, knob, &w.layers) } else { after.set_carousel(device, module, knob, &w.layers) };
    if !put {
        return Err("screen_wizard_refused");
    }
    after.set_carousel_base(module, w.with_base);
    // Both back to their own first, so a key the one held does not stand in the other's way.
    after.set_carousel_display(module, None);
    after.set_carousel_switch(module, None);
    let display = matches!(upto, WizardStep::Show | WizardStep::Switch | WizardStep::Done);
    let switch = matches!(upto, WizardStep::Switch | WizardStep::Done);
    if display && w.display.is_some() && !after.set_carousel_display(module, w.display.clone()) {
        return Err("screen_wizard_refused");
    }
    if switch && w.switch.is_some() && !after.set_carousel_switch(module, w.switch.clone()) {
        return Err("screen_wizard_refused");
    }
    Ok(after)
}

/// The swipe list of a wizard put in `config` as it will be: presses moved to their zone, the
/// functions chosen for the four knobs put on, its places taken away, then its new ones added
/// (`SurfaceConfig::add_place`), with the control each new one went on, so what the wizard says of
/// a new place is what the file makes of it. `Err` with the note when one is refused, also a place
/// struck through that the list no longer has.
pub(in crate::ui) fn with_places(config: &SurfaceConfig, w: &CarouselWizard) -> Result<(SurfaceConfig, Vec<String>), &'static str> {
    let Some(module) = w.module.as_deref() else { return Err("screen_wizard_no_knob") };
    let layer = w.layer.as_deref();
    let mut after = config.clone();
    for n in &w.to_strip {
        if !after.press_to_the_strip(module, layer, *n) {
            return Err("screen_wizard_refused");
        }
    }
    for (n, p) in &w.on_knobs {
        after.put_on_place(layer, module, *n, p.f, p.on_the_knob).ok_or("screen_wizard_place_refused")?;
    }
    let places = after.swipe_list(module, layer).map(|l| l.places).unwrap_or_default();
    let mut at: Vec<usize> = Vec::new();
    for n in &w.removed {
        at.push(places.iter().position(|p| p == n).ok_or("screen_wizard_refused")?);
    }
    at.sort_unstable();
    for i in at.into_iter().rev() {
        if !after.remove_place(module, layer, i) {
            return Err("screen_wizard_refused");
        }
    }
    let mut went = Vec::new();
    for p in &w.added {
        went.push(after.add_place(layer, module, p.f, p.on_the_knob).ok_or("screen_wizard_place_refused")?);
    }
    Ok((after, went))
}

impl SdrRemoteApp {
    /// Starts the wizard for the shown panel: adding (`changing` None) or changing the carousel
    /// of a module, or with `swipe` the swipe list of an N4 Pro in the layer the window shows.
    /// Whatever waits for a press stops and a panel PTT is let go (`surface_stop_waiting`); its
    /// buttons are not drawn while a layer's keys or a way back are learned. Not while a question of
    /// the window is open: that is answered first (`surface_wizard_free`).
    pub(in crate::ui) fn surface_carousel_wizard_start(&mut self, changing: Option<String>, swipe: bool) {
        if !self.surface_wizard_free() {
            return;
        }
        let panel = self.surface_shown_panel.clone();
        let has_n4 = self.surface_modules_of(&panel).iter().any(|m| m.1 == Module::N4Pro);
        let mut w = CarouselWizard {
            panel,
            changing: changing.clone(),
            kind: if swipe { WizardKind::Swipe } else { WizardKind::Layers },
            step: WizardStep::Kind,
            module: changing.clone(),
            knob: None,
            layers: Vec::new(),
            with_base: false,
            new_layer: String::new(),
            display: None,
            switch: None,
            picking: false,
            layer: self.surface_shown_layer(),
            removed: Vec::new(),
            added: Vec::new(),
            on_knobs: Vec::new(),
            to_strip: Vec::new(),
            target: None,
            offer: None,
            search: String::new(),
            note: String::new(),
        };
        if let Some(c) = changing.as_deref().and_then(|m| self.surface_config.carousel_of(m)).filter(|_| !swipe) {
            w.knob = Some(c.knob.clone());
            w.layers = c.layers.clone();
            w.with_base = c.with_base;
            w.display = c.display.clone();
            w.switch = c.switch.clone();
        }
        w.step = w.steps(has_n4)[0];
        if swipe && w.module.is_none() {
            w.module = self.surface_carousel_wizard_only_n4(&w.panel);
        }
        log::info!("Surface: the carousel wizard started on {} ({})", w.panel, changing.as_deref().unwrap_or("a new one"));
        self.surface_stop_waiting("the carousel wizard started");
        self.surface_carousel_wizard = Some(w);
    }

    /// Cancel, Escape, the window closed or showing another panel: nothing changed, also not
    /// by the question Done asked, which goes with it.
    pub(in crate::ui) fn surface_carousel_wizard_cancel(&mut self, why: &str) {
        let waits = self.surface_wizard_waits();
        if self.surface_carousel_wizard.take().is_some() {
            if waits {
                self.surface_cut_ask = None;
            }
            log::info!("Surface: the carousel wizard stopped ({why}), nothing changed");
        }
    }

    /// The open question is the one the wizard's Done or Remove asked (`CutAsk::by_wizard`): the
    /// wizard waits on it, and only its answer makes the wizard's change and ends the wizard. Once
    /// that question is gone (answered with Cancel, no longer holding, or put aside by another
    /// change in the window) the wizard is back at Done with its answers.
    pub(in crate::ui) fn surface_wizard_waits(&self) -> bool {
        self.surface_carousel_wizard.is_some() && self.surface_cut_ask.as_ref().is_some_and(|a| a.by_wizard)
    }

    /// No question of a cut open (the window's, or the one the wizard's own Done asked): only then may
    /// the wizard start, write or take away, so it never writes past a question.
    pub(in crate::ui) fn surface_wizard_free(&self) -> bool {
        self.surface_cut_ask.is_none()
    }

    /// The wizard's own change (Done or Remove), made as any change in the window: at once, and then
    /// the wizard is done; or asked first, and then that question is marked as the wizard's. The
    /// wizard is free when it gets here (`surface_wizard_free`), so a question now open is the one
    /// this change just asked.
    fn surface_wizard_cut(&mut self, cut: WindowCut, module: &str) {
        self.surface_window_cut(cut);
        match self.surface_cut_ask.as_mut() {
            Some(ask) => ask.by_wizard = true,
            None => {
                self.surface_carousel_wizard = None;
                self.surface_carousel_knob.remove(module);
            }
        }
    }

    fn surface_carousel_wizard_has_n4(&self, panel: &str) -> bool {
        self.surface_modules_of(panel).iter().any(|m| m.1 == Module::N4Pro)
    }

    /// The N4 Pro of a panel with one (an N4 Pro is a panel of its own, so there is one there):
    /// the swipe list's, without asking.
    fn surface_carousel_wizard_only_n4(&self, panel: &str) -> Option<String> {
        let n4s: Vec<String> = self.surface_modules_of(panel).into_iter().filter(|m| m.1 == Module::N4Pro).map(|m| m.0).collect();
        (n4s.len() == 1).then(|| n4s[0].clone())
    }

    /// Back one question. Not under a question that is open: its answer comes first, as for Done.
    pub(in crate::ui) fn surface_carousel_wizard_back(&mut self) {
        if !self.surface_wizard_free() {
            return;
        }
        let Some(w) = self.surface_carousel_wizard.as_ref() else { return };
        let steps = w.steps(self.surface_carousel_wizard_has_n4(&w.panel));
        let at = steps.iter().position(|s| *s == w.step).unwrap_or(0);
        if let Some(w) = self.surface_carousel_wizard.as_mut() {
            w.step = steps[at.saturating_sub(1)];
            w.picking = false;
            w.note.clear();
        }
    }

    /// On to the next question, when this one is answered; else the note says what is missing. Not
    /// under a question that is open: its answer comes first, as for Done.
    pub(in crate::ui) fn surface_carousel_wizard_next(&mut self) {
        if !self.surface_wizard_free() {
            return;
        }
        let Some(w) = self.surface_carousel_wizard.clone() else { return };
        if let Err(note) = self.surface_carousel_wizard_answered(&w) {
            if let Some(w) = self.surface_carousel_wizard.as_mut() {
                w.note = rust_i18n::t!(note).to_string();
            }
            return;
        }
        let steps = w.steps(self.surface_carousel_wizard_has_n4(&w.panel));
        let at = steps.iter().position(|s| *s == w.step).unwrap_or(0);
        let only = self.surface_carousel_wizard_only_n4(&w.panel);
        let is_n4 = w.module.as_deref().is_some_and(|m| self.module_of(m) == Some(Module::N4Pro));
        if let Some(w) = self.surface_carousel_wizard.as_mut() {
            w.step = steps[(at + 1).min(steps.len() - 1)];
            w.picking = false;
            w.note.clear();
            if w.step == WizardStep::SwipeLayer && !is_n4 {
                w.module = only;
            }
        }
    }

    /// Whether the question the wizard is at is answered: `Err` with the note when not.
    fn surface_carousel_wizard_answered(&self, w: &CarouselWizard) -> Result<(), &'static str> {
        let device = |m: &str| self.surface_carousel_device(m).ok_or("screen_wizard_refused");
        match w.step {
            WizardStep::Kind => Ok(()),
            WizardStep::Knob => w.knob.as_ref().map(|_| ()).ok_or("screen_wizard_no_knob"),
            WizardStep::Layers | WizardStep::Show | WizardStep::Switch => {
                let module = w.module.as_deref().ok_or("screen_wizard_no_knob")?;
                let after = with_carousel(&self.surface_config, &device(module)?, w, w.step)?;
                let c = after.carousel_of(module).ok_or("screen_wizard_refused")?;
                match w.step {
                    WizardStep::Show if c.shown_on().is_none() => Err("screen_wizard_needs_a_screen"),
                    WizardStep::Switch if c.switched_by().is_none() => Err("screen_wizard_needs_a_switch"),
                    _ => Ok(()),
                }
            }
            WizardStep::SwipeLayer => w.module.as_ref().map(|_| ()).ok_or("screen_wizard_no_n4"),
            WizardStep::SwipeKnobs => {
                let module = w.module.as_deref().ok_or("screen_wizard_no_n4")?;
                if self.surface_config.has_a_free_knob(module, w.layer.as_deref()) {
                    Ok(())
                } else {
                    Err("screen_place_no_free_knob")
                }
            }
            WizardStep::SwipePlaces => with_places(&self.surface_config, w).map(|_| ()),
            WizardStep::Done => Ok(()),
        }
    }

    /// Done: the carousel or swipe list goes into the file at once, asked first when it would take
    /// a layer its last way in. Refused, the wizard stays with the note. Not under a question that
    /// is open already: its answer is not the wizard's to give, and a cut would write past it.
    pub(in crate::ui) fn surface_carousel_wizard_done(&mut self) {
        if !self.surface_wizard_free() {
            return;
        }
        let Some(w) = self.surface_carousel_wizard.clone() else { return };
        let made = match w.kind {
            WizardKind::Layers => {
                let module = w.module.clone().unwrap_or_default();
                self.surface_carousel_device(&module).ok_or("screen_wizard_refused").and_then(|device| with_carousel(&self.surface_config, &device, &w, WizardStep::Done))
            }
            WizardKind::Swipe => with_places(&self.surface_config, &w).map(|(after, _)| after),
        };
        let after = match made {
            Ok(after) => after,
            Err(note) => {
                if let Some(w) = self.surface_carousel_wizard.as_mut() {
                    w.note = rust_i18n::t!(note).to_string();
                }
                return;
            }
        };
        let module = w.module.clone().unwrap_or_default();
        let what = match w.kind {
            WizardKind::Layers => format!("{module} carousel set by the wizard: {} on {}", w.layers.join(","), w.knob.as_deref().unwrap_or("")),
            WizardKind::Swipe => format!(
                "{module} swipe list in {} set by the wizard: {} places away, {} added, {} on the knobs, {} presses to the strip",
                w.layer.as_deref().unwrap_or("the base"),
                w.removed.len(),
                w.added.len(),
                w.on_knobs.len(),
                w.to_strip.len()
            ),
        };
        self.surface_wizard_cut(WindowCut::Learned { after: Box::new(after), what }, &module);
    }

    /// Takes the carousel being changed away, as the window does (asked first when that takes a layer
    /// its last way in).
    pub(in crate::ui) fn surface_carousel_wizard_remove(&mut self) {
        if !self.surface_wizard_free() {
            return;
        }
        let Some(module) = self.surface_carousel_wizard.as_ref().and_then(|w| w.changing.clone()) else { return };
        self.surface_wizard_cut(WindowCut::Carousel { serial: module.clone(), knob: None, list: Vec::new() }, &module);
    }

    /// Whether a click on `control` of `serial` in the drawing answers the wizard's question, for
    /// the drawing to light it up: `None` while the question takes no click.
    pub(in crate::ui) fn surface_carousel_wizard_takes(&self, serial: &str, control: &str) -> Option<bool> {
        let w = self.surface_carousel_wizard.as_ref()?;
        let here = self.surface_panel(serial) == w.panel;
        match w.step {
            WizardStep::Knob => Some(here && self.surface_carousel_wizard_knob_free(w, serial, control)),
            WizardStep::Show | WizardStep::Switch if w.picking => Some(here && self.surface_carousel_wizard_key(w, serial, control).is_ok()),
            WizardStep::SwipeLayer => Some(here && self.module_of(serial) == Some(Module::N4Pro)),
            _ => None,
        }
    }

    /// A knob a Layer carousel can be on (`Module::carousel_knobs`), on a module without one, or the
    /// module whose carousel is changed.
    fn surface_carousel_wizard_knob_free(&self, w: &CarouselWizard, serial: &str, control: &str) -> bool {
        let fits = self.module_of(serial).is_some_and(|m| m.carousel_knobs().contains(&control));
        let module_ok = match &w.changing {
            Some(m) => m == serial,
            None => self.surface_config.carousel_of(serial).is_none(),
        };
        fits && module_ok
    }

    /// A key for the screen or the switch of the wizard's carousel: refused with the note when the
    /// file would not take it.
    fn surface_carousel_wizard_key(&self, w: &CarouselWizard, serial: &str, control: &str) -> Result<(String, String), &'static str> {
        if !control.starts_with("key") {
            return Err("screen_wizard_not_here");
        }
        let key = (serial.to_string(), control.to_string());
        let mut tried = w.clone();
        match w.step {
            WizardStep::Show => tried.display = Some(key.clone()),
            _ => tried.switch = Some(key.clone()),
        }
        let device = self.surface_carousel_device(w.module.as_deref().unwrap_or_default()).ok_or("screen_wizard_refused")?;
        with_carousel(&self.surface_config, &device, &tried, w.step).map(|_| key)
    }

    /// A click in the drawing while the wizard runs: the knob, the key for the screen or the
    /// switch, or the N4 Pro of a swipe list. One it does not take says why, also while the question
    /// takes no click, so a click does nothing else meanwhile. True while the wizard runs.
    pub(in crate::ui) fn surface_carousel_wizard_click(&mut self, serial: &str, control: &str) -> bool {
        let Some(w) = self.surface_carousel_wizard.clone() else { return false };
        let Some(takes) = self.surface_carousel_wizard_takes(serial, control) else {
            self.surface_carousel_wizard_set(|w| w.note = rust_i18n::t!("screen_wizard_not_here").to_string());
            return true;
        };
        let note = if self.surface_panel(serial) != w.panel { Some("screen_other_panel") } else { None };
        let Some(w_now) = self.surface_carousel_wizard.as_mut() else { return false };
        if let Some(note) = note {
            w_now.note = rust_i18n::t!(note).to_string();
            return true;
        }
        match w.step {
            WizardStep::Knob if takes => {
                w_now.module = Some(serial.to_string());
                w_now.knob = Some(control.to_string());
                w_now.note.clear();
            }
            WizardStep::Knob => {
                let has_one = self.surface_config.carousel_of(serial).is_some() && w.changing.is_none();
                let note = if has_one { "screen_wizard_has_one" } else { "screen_wizard_not_here" };
                if let Some(w_now) = self.surface_carousel_wizard.as_mut() {
                    w_now.note = rust_i18n::t!(note).to_string();
                }
            }
            WizardStep::Show | WizardStep::Switch => {
                let answer = self.surface_carousel_wizard_key(&w, serial, control);
                if let Some(w_now) = self.surface_carousel_wizard.as_mut() {
                    match answer {
                        Ok(key) => {
                            match w.step {
                                WizardStep::Show => w_now.display = Some(key),
                                _ => w_now.switch = Some(key),
                            }
                            w_now.picking = false;
                            w_now.note.clear();
                        }
                        Err(note) => w_now.note = rust_i18n::t!(note).to_string(),
                    }
                }
            }
            WizardStep::SwipeLayer if takes => {
                w_now.module = Some(serial.to_string());
                w_now.clear_places();
                w_now.note.clear();
            }
            _ => w_now.note = rust_i18n::t!("screen_wizard_not_here").to_string(),
        }
        true
    }

    /// Above the carousels of the drawing: "Add a carousel", and "Change" for each carousel of the
    /// panel and each swipe list of its N4 Pros in the layer the window shows. Off while a question of
    /// the window is open (`surface_wizard_free`).
    pub(in crate::ui) fn render_wizard_buttons(&mut self, ui: &mut egui::Ui, panel: &str) {
        let modules = self.surface_modules_of(panel);
        let layer = self.surface_shown_layer();
        let carousels: Vec<String> = modules.iter().filter(|m| self.surface_config.carousel_of(&m.0).is_some()).map(|m| m.0.clone()).collect();
        let lists: Vec<String> = modules.iter().filter(|m| m.1 == Module::N4Pro && self.surface_config.swipe_list(&m.0, layer.as_deref()).is_some()).map(|m| m.0.clone()).collect();
        let free = self.surface_wizard_free();
        let can = free && modules.iter().any(|m| !m.1.carousel_knobs().is_empty());
        let mut start = None;
        ui.horizontal_wrapped(|ui| {
            let add = ui
                .add_enabled(can, egui::Button::new(rust_i18n::t!("screen_wizard_add").to_string()))
                .on_hover_text(rust_i18n::t!("screen_wizard_add_hover").to_string())
                .on_disabled_hover_text(rust_i18n::t!("screen_wizard_add_disabled").to_string());
            if add.clicked() {
                start = Some((None, false));
            }
            for serial in carousels {
                if ui.add_enabled(free, egui::Button::new(rust_i18n::t!("screen_wizard_change", what = self.module_shown(&serial)).to_string())).on_hover_text(rust_i18n::t!("screen_wizard_change_hover").to_string()).clicked() {
                    start = Some((Some(serial), false));
                }
            }
            for serial in lists {
                if ui.add_enabled(free, egui::Button::new(rust_i18n::t!("screen_wizard_change_swipe", what = self.module_shown(&serial)).to_string())).on_hover_text(rust_i18n::t!("screen_wizard_change_hover").to_string()).clicked() {
                    start = Some((Some(serial), true));
                }
            }
        });
        if let Some((changing, swipe)) = start {
            self.surface_carousel_wizard_start(changing, swipe);
        }
    }

    /// The wizard's question, its answers and Back, Cancel, Next or Done, above the drawing.
    pub(in crate::ui) fn render_carousel_wizard(&mut self, ui: &mut egui::Ui, layers: &[String]) {
        let Some(w) = self.surface_carousel_wizard.clone() else { return };
        if w.panel != self.surface_shown_panel {
            return self.surface_carousel_wizard_cancel("the panel window shows another panel");
        }
        let has_n4 = self.surface_carousel_wizard_has_n4(&w.panel);
        let steps = w.steps(has_n4);
        let at = steps.iter().position(|s| *s == w.step).unwrap_or(0);
        let frame = sdr_remote_theme::group(ui);
        frame.show(ui, |ui| {
            let title = if w.changing.is_some() { "screen_wizard_title_change" } else { "screen_wizard_title_add" };
            ui.label(super::look::heading(format!("{} ({}/{})", rust_i18n::t!(title), at + 1, steps.len())));
            let question = match w.step {
                WizardStep::Kind => "screen_wizard_q_kind",
                WizardStep::Knob => "screen_wizard_q_knob",
                WizardStep::Layers => "screen_wizard_q_layers",
                WizardStep::Show => "screen_wizard_q_show",
                WizardStep::Switch => "screen_wizard_q_switch",
                WizardStep::SwipeLayer => "screen_wizard_q_swipe_layer",
                WizardStep::SwipeKnobs => "screen_wizard_q_swipe_knobs",
                WizardStep::SwipePlaces => "screen_wizard_q_places",
                WizardStep::Done => "screen_wizard_q_done",
            };
            ui.label(super::look::question(rust_i18n::t!(question)));
            match w.step {
                WizardStep::Kind => self.render_wizard_kind(ui, &w),
                WizardStep::Knob => self.render_wizard_knob(ui, &w),
                WizardStep::Layers => self.render_wizard_layers(ui, &w, layers),
                WizardStep::Show | WizardStep::Switch => self.render_wizard_key(ui, &w),
                WizardStep::SwipeLayer => self.render_wizard_swipe_layer(ui, &w, layers),
                WizardStep::SwipeKnobs => self.render_wizard_swipe_knobs(ui, &w),
                WizardStep::SwipePlaces => self.render_wizard_places(ui, &w),
                WizardStep::Done => self.render_wizard_summary(ui, &w),
            }
            if let Some(note) = self.surface_carousel_wizard.as_ref().map(|w| w.note.clone()).filter(|n| !n.is_empty()) {
                ui.label(super::look::note(note));
            }
            // Under a question, its own or the window's, only Cancel: the question is answered first,
            // and Done and Remove would do nothing (`surface_wizard_free`).
            let free = self.surface_wizard_free();
            ui.horizontal(|ui| {
                if at > 0 && ui.add_enabled(free, egui::Button::new(rust_i18n::t!("screen_wizard_back").to_string())).clicked() {
                    self.surface_carousel_wizard_back();
                }
                if ui.button(rust_i18n::t!("screen_cancel").to_string()).clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    self.surface_carousel_wizard_cancel("cancelled");
                    return;
                }
                if w.step == WizardStep::Done {
                    if ui.add_enabled(free, egui::Button::new(rust_i18n::t!("screen_wizard_done").to_string())).clicked() {
                        self.surface_carousel_wizard_done();
                    }
                    if w.changing.is_some() && w.kind == WizardKind::Layers && ui.add_enabled(free, egui::Button::new(rust_i18n::t!("screen_wizard_remove").to_string())).clicked() {
                        self.surface_carousel_wizard_remove();
                    }
                } else if ui.add_enabled(free, egui::Button::new(rust_i18n::t!("screen_wizard_next").to_string())).clicked() {
                    self.surface_carousel_wizard_next();
                }
            });
        });
    }

    /// A change of the wizard's answers; the note of the last refusal goes, unless `set` sets one.
    fn surface_carousel_wizard_set(&mut self, set: impl FnOnce(&mut CarouselWizard)) {
        if let Some(w) = self.surface_carousel_wizard.as_mut() {
            w.note.clear();
            set(w);
        }
    }

    fn render_wizard_kind(&mut self, ui: &mut egui::Ui, w: &CarouselWizard) {
        for (kind, text) in [(WizardKind::Layers, "screen_wizard_kind_layers"), (WizardKind::Swipe, "screen_wizard_kind_swipe")] {
            if ui.radio(w.kind == kind, rust_i18n::t!(text).to_string()).clicked() {
                self.surface_carousel_wizard_set(|w| {
                    w.kind = kind;
                    w.module = None;
                    w.knob = None;
                });
            }
        }
    }

    fn render_wizard_knob(&mut self, ui: &mut egui::Ui, w: &CarouselWizard) {
        let modules: Vec<(String, Module)> = self.surface_modules_of(&w.panel).into_iter().filter(|m| !m.1.carousel_knobs().is_empty()).map(|m| (m.0, m.1)).collect();
        ui.horizontal_wrapped(|ui| {
            for (serial, module) in modules {
                for k in module.carousel_knobs() {
                    let chosen = w.module.as_deref() == Some(serial.as_str()) && w.knob.as_deref() == Some(*k);
                    let free = self.surface_carousel_wizard_knob_free(w, &serial, k);
                    let text = format!("{} {}", self.module_shown(&serial), super::control_shown(k));
                    let pick = ui.add_enabled(free, egui::SelectableLabel::new(chosen, text)).on_disabled_hover_text(rust_i18n::t!(if w.changing.is_some() { "screen_wizard_not_here" } else { "screen_wizard_has_one" }).to_string());
                    if pick.clicked() {
                        let (s, k) = (serial.clone(), k.to_string());
                        self.surface_carousel_wizard_set(|w| {
                            w.module = Some(s);
                            w.knob = Some(k);
                        });
                    }
                }
            }
        });
    }

    fn render_wizard_layers(&mut self, ui: &mut egui::Ui, w: &CarouselWizard, layers: &[String]) {
        let mut list = w.layers.clone();
        ui.horizontal_wrapped(|ui| {
            let mut moved = None;
            let mut out = None;
            for (i, l) in list.iter().enumerate() {
                ui.label(format!("{} {l}", i + 1));
                if i > 0 && ui.small_button("<").clicked() {
                    moved = Some((i, i - 1));
                }
                if i + 1 < list.len() && ui.small_button(">").clicked() {
                    moved = Some((i, i + 1));
                }
                if ui.small_button("x").clicked() {
                    out = Some(i);
                }
                crate::ui::helpers::rule(ui);
            }
            if let Some((a, b)) = moved {
                list.swap(a, b);
            }
            if let Some(i) = out {
                list.remove(i);
            }
        });
        ui.horizontal_wrapped(|ui| {
            let free: Vec<&String> = layers.iter().filter(|l| !list.contains(l)).collect();
            if !free.is_empty() {
                ui.label(rust_i18n::t!("screen_carousel_add").to_string());
            }
            for l in free {
                if ui.small_button(l.as_str()).clicked() {
                    list.push(l.clone());
                }
            }
        });
        let mut new_layer = w.new_layer.clone();
        let mut note = None;
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut new_layer).desired_width(100.0).hint_text(rust_i18n::t!("screen_layer_new").to_string()));
            if ui.small_button("+").clicked() {
                let name = new_layer.trim().to_string();
                if SurfaceConfig::layer_name_fits(&name) && !name.is_empty() && !list.contains(&name) {
                    list.push(name);
                    new_layer.clear();
                } else {
                    note = Some(rust_i18n::t!("screen_layer_name_bad").to_string());
                }
            }
        });
        let mut with_base = w.with_base;
        ui.checkbox(&mut with_base, rust_i18n::t!("screen_carousel_with_base").to_string()).on_hover_text(rust_i18n::t!("screen_carousel_with_base_hover").to_string());
        if list != w.layers || new_layer != w.new_layer || with_base != w.with_base || note.is_some() {
            if let Some(wz) = self.surface_carousel_wizard.as_mut() {
                wz.layers = list;
                wz.new_layer = new_layer;
                wz.with_base = with_base;
                wz.note = note.unwrap_or_default();
            }
        }
    }

    fn render_wizard_key(&mut self, ui: &mut egui::Ui, w: &CarouselWizard) {
        let show = w.step == WizardStep::Show;
        let chosen = if show { &w.display } else { &w.switch };
        let module = w.module.clone().unwrap_or_default();
        let device = self.surface_carousel_device(&module).unwrap_or_default();
        // Its own, as the carousel would have it with nothing chosen.
        let mut own = w.clone();
        if show {
            own.display = None;
        } else {
            own.switch = None;
        }
        let own_one = with_carousel(&self.surface_config, &device, &own, w.step).ok().and_then(|c| c.carousel_of(&module).cloned()).and_then(|c| if show { c.shown_on() } else { c.switched_by() });
        ui.horizontal_wrapped(|ui| {
            if own_one.is_some() {
                let text = if show { "screen_carousel_own_screen" } else { "screen_carousel_own_press" };
                if ui.radio(chosen.is_none() && !w.picking, rust_i18n::t!(text).to_string()).clicked() {
                    self.surface_carousel_wizard_set(|w| {
                        w.picking = false;
                        if show {
                            w.display = None;
                        } else {
                            w.switch = None;
                        }
                    });
                }
            }
            let key_text = match chosen {
                Some((m, k)) => format!("{} ({} {})", rust_i18n::t!("screen_carousel_choose_key"), self.module_shown(m), super::control_shown(k)),
                None => rust_i18n::t!("screen_carousel_choose_key").to_string(),
            };
            if ui.radio(chosen.is_some() || w.picking, key_text).clicked() {
                self.surface_carousel_wizard_set(|w| w.picking = true);
            }
        });
        if w.picking {
            ui.label(super::look::note(rust_i18n::t!("screen_wizard_click_key")));
        }
    }

    fn render_wizard_swipe_layer(&mut self, ui: &mut egui::Ui, w: &CarouselWizard, layers: &[String]) {
        let n4s: Vec<String> = self.surface_modules_of(&w.panel).into_iter().filter(|m| m.1 == Module::N4Pro).map(|m| m.0).collect();
        // One N4 Pro is chosen already: only the layer is asked.
        let n4s = if n4s.len() > 1 { n4s } else { Vec::new() };
        ui.horizontal_wrapped(|ui| {
            for serial in n4s {
                if ui.selectable_label(w.module.as_deref() == Some(serial.as_str()), self.module_shown(&serial)).clicked() {
                    self.surface_carousel_wizard_set(|w| {
                        w.module = Some(serial);
                        w.clear_places();
                    });
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            let base = std::iter::once(None).chain(layers.iter().cloned().map(Some));
            for l in base {
                let text = l.clone().unwrap_or_else(|| rust_i18n::t!("screen_layer_base").to_string());
                if ui.selectable_label(w.layer == l, text).clicked() {
                    self.surface_carousel_wizard_set(|w| {
                        w.layer = l;
                        w.clear_places();
                    });
                }
            }
        });
    }

    fn render_wizard_swipe_knobs(&mut self, ui: &mut egui::Ui, w: &CarouselWizard) {
        let Some(module) = w.module.as_deref() else { return };
        for n in 0..n4pro::RINGS {
            let keeps = self.surface_config.keeps_its_place(module, n, w.layer.as_deref());
            let text = if keeps { "screen_wizard_keeps" } else { "screen_wizard_swipes" };
            ui.label(format!("{} {}: {}", rust_i18n::t!("screen_wizard_knob"), n + 1, rust_i18n::t!(text)));
        }
        ui.label(super::look::explain(rust_i18n::t!("screen_wizard_keeps_hover")));
    }

    /// The places step: the four knobs (places 1 to 4) with what is on them or "empty", a function
    /// to choose for each that does not keep its place; the places past them, to take away, and a
    /// press a carousel's knob would make dead, to move to its zone; the new places as the file will
    /// make them (`with_places`); and the functions that would go where they are chosen for, in a
    /// scroll area of their own.
    fn render_wizard_places(&mut self, ui: &mut egui::Ui, w: &CarouselWizard) {
        let Some(module) = w.module.clone() else { return };
        let layer = w.layer.clone();
        let names = self.radio_names();
        let mut next = w.clone();
        ui.label(super::look::explain(rust_i18n::t!("screen_wizard_places_explain")));
        let place_label = |n: usize| format!("{} {}", rust_i18n::t!("screen_wizard_place"), super::place_number_shown(n));
        let empty = rust_i18n::t!("screen_wizard_empty").to_string();
        for n in 0..n4pro::RINGS {
            let keeps = self.surface_config.keeps_its_place(&module, n, layer.as_deref());
            let now = self.surface_place_text(&module, layer.as_deref(), n).unwrap_or_else(|| empty.clone());
            ui.horizontal(|ui| {
                ui.label(format!("{}: {now}", place_label(n)));
                if keeps {
                    ui.label(super::look::explain(rust_i18n::t!("screen_wizard_fixed")));
                    return;
                }
                if let Some((_, p)) = next.on_knobs.iter().find(|(k, _)| *k == n) {
                    ui.label(super::look::emphasis(ui, format!("-> {}", names.label(p.f.label()))));
                    if ui.small_button("x").clicked() {
                        next.on_knobs.retain(|(k, _)| *k != n);
                    }
                }
                let chosen = next.target == Some(n);
                if ui.selectable_label(chosen, rust_i18n::t!("screen_wizard_choose").to_string()).clicked() {
                    next.target = if chosen { None } else { Some(n) };
                }
            });
        }
        let places = self.surface_config.swipe_list(&module, layer.as_deref()).map(|l| l.places).unwrap_or_default();
        let dead = self.surface_config.presses_under_the_carousel(&module, layer.as_deref());
        for n in places.iter().copied().filter(|n| *n >= n4pro::RINGS) {
            let what = self.surface_place_text(&module, layer.as_deref(), n).unwrap_or_else(|| empty.clone());
            ui.horizontal(|ui| {
                let gone = next.removed.contains(&n);
                let text = format!("{}: {what}", place_label(n));
                ui.label(if gone { RichText::new(text).strikethrough() } else { RichText::new(text) });
                if ui.small_button(if gone { "+" } else { "x" }).clicked() {
                    if gone {
                        next.removed.retain(|r| *r != n);
                    } else {
                        next.removed.push(n);
                    }
                }
                if let Some((_, free)) = dead.iter().find(|(d, _)| *d == n).filter(|_| !gone) {
                    if next.to_strip.contains(&n) {
                        ui.label(super::look::emphasis(ui, rust_i18n::t!("screen_wizard_on_strip")));
                        if ui.small_button("x").clicked() {
                            next.to_strip.retain(|t| *t != n);
                        }
                    } else {
                        ui.label(super::look::note(rust_i18n::t!("screen_wizard_press_dead")));
                        if ui.add_enabled(*free, egui::Button::new(rust_i18n::t!("screen_wizard_to_strip").to_string()).small()).clicked() {
                            next.to_strip.push(n);
                        }
                    }
                }
            });
        }
        // The new places as the file makes them: their numbers are those `add_place` gives.
        let went = with_places(&self.surface_config, &next).map(|(_, went)| went).unwrap_or_default();
        let knob_fits = self.surface_config.press_fits_on_the_knob(&module, layer.as_deref());
        let mut out = None;
        let mut flip = None;
        for (j, p) in next.added.iter().enumerate() {
            let number = went.get(j).and_then(|c| sdr_remote_surface::mapping::place_number(c));
            ui.horizontal(|ui| {
                let at = number.map_or_else(|| rust_i18n::t!("screen_wizard_place").to_string(), place_label);
                ui.label(format!("{at}: {}", names.label(p.f.label())));
                // A press goes on its zone, or where no carousel's knob goes with the list, on the knob.
                let a_press = sdr_remote_surface::mapping::new_place_part(p.f, true) == Some("knobpress0");
                if a_press && knob_fits {
                    let text = if p.on_the_knob { "screen_wizard_on_knob" } else { "screen_wizard_on_strip" };
                    if ui.small_button(rust_i18n::t!(text).to_string()).on_hover_text(rust_i18n::t!("screen_wizard_press_where_hover").to_string()).clicked() {
                        flip = Some(j);
                    }
                }
                if ui.small_button("x").clicked() {
                    out = Some(j);
                }
            });
        }
        if let Some(j) = flip {
            next.added[j].on_the_knob = !next.added[j].on_the_knob;
        }
        if let Some(j) = out {
            next.added.remove(j);
        }
        let heading = match next.target {
            Some(n) => rust_i18n::t!("screen_wizard_for_place", n = super::place_number_shown(n)).to_string(),
            None => rust_i18n::t!("screen_wizard_for_new").to_string(),
        };
        ui.label(super::look::heading(heading));
        ui.add(egui::TextEdit::singleline(&mut next.search).desired_width(160.0).hint_text(rust_i18n::t!("screen_wizard_search").to_string()));
        let key = next.offer_key();
        let offer = match &next.offer {
            Some((k, offer)) if *k == key => offer.clone(),
            _ => {
                let offer: Vec<RadioFunction> = RadioFunction::ALL.iter().copied().filter(|f| with_places(&self.surface_config, &next.with_chosen(*f)).is_ok()).collect();
                next.offer = Some((key, offer.clone()));
                offer
            }
        };
        let needle = next.search.to_lowercase();
        let mut pick = None;
        egui::ScrollArea::vertical().id_salt("wizard_functions").max_height(140.0).auto_shrink([false, true]).show(ui, |ui| {
            for f in offer {
                let label = names.label(f.label());
                if !needle.is_empty() && !label.to_lowercase().contains(&needle) {
                    continue;
                }
                if ui.selectable_label(false, &label).clicked() {
                    pick = Some(f);
                }
            }
        });
        next.note = w.note.clone();
        if let Some(f) = pick {
            let tried = next.with_chosen(f);
            match with_places(&self.surface_config, &tried) {
                Ok(_) => {
                    next = CarouselWizard { offer: next.offer.clone(), search: next.search.clone(), ..tried };
                    next.target = None;
                    next.note.clear();
                }
                Err(n) => next.note = rust_i18n::t!(n).to_string(),
            }
        }
        if next != *w {
            self.surface_carousel_wizard = Some(next);
        }
    }

    fn render_wizard_summary(&mut self, ui: &mut egui::Ui, w: &CarouselWizard) {
        let module = w.module.as_deref().map(|m| self.module_shown(m)).unwrap_or_default();
        match w.kind {
            WizardKind::Layers => {
                let knob = w.knob.as_deref().map(super::control_shown).unwrap_or_default();
                ui.label(format!("{module} {knob}"));
                let mut stops = w.layers.join(" > ");
                if w.with_base {
                    stops = format!("{} > {stops}", rust_i18n::t!("screen_layer_base"));
                }
                ui.label(stops);
                let own = |chosen: &Option<(String, String)>, own: &str| chosen.as_ref().map_or_else(|| rust_i18n::t!(own).to_string(), |(m, k)| format!("{} {}", self.module_shown(m), super::control_shown(k)));
                ui.label(format!("{} {}", rust_i18n::t!("screen_carousel_shown_on"), own(&w.display, "screen_carousel_own_screen")));
                ui.label(format!("{} {}", rust_i18n::t!("screen_carousel_switched_by"), own(&w.switch, "screen_carousel_own_press")));
            }
            WizardKind::Swipe => {
                let names = self.radio_names();
                ui.label(format!("{module}, {}", w.layer.clone().unwrap_or_else(|| rust_i18n::t!("screen_layer_base").to_string())));
                ui.label(format!("{}: {}", rust_i18n::t!("screen_wizard_places_away"), w.removed.len()));
                let added: Vec<String> = w.added.iter().chain(w.on_knobs.iter().map(|(_, p)| p)).map(|p| names.label(p.f.label())).collect();
                ui.label(format!("{}: {}", rust_i18n::t!("screen_wizard_places_added"), added.join(", ")));
            }
        }
    }
}
