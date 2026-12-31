// SPDX-License-Identifier: GPL-2.0-or-later
//! The group wizard of the drawing: a group made or changed one question at a time, in the layer
//! that is on. Its name, the key that switches it there, and its members (a knob, its function
//! while the group is on, and the screen that shows it). A key and a member are chosen by a click
//! in the drawing or on the panel itself. Nothing goes into the panel file before Done, and then all
//! of it at once, as a control learned in the panel window (`WindowCut::Learned`): a change that would take a
//! layer its last way in is asked first. Cancel, Escape, another layer or panel, and closing the
//! window leave the file as it was.

use sdr_remote_logic::panel_look::PanelView;
use sdr_remote_surface::mapping::{turns, Member, SurfaceConfig};
use sdr_remote_surface::{ControlKind, InputValue, RadioFunction};

use super::super::SdrRemoteApp;
use super::{control_shown, screen_of, WindowCut};

/// A question of the group wizard.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(in crate::ui) enum GroupStep {
    /// The group's name: a new one, or one of this panel that gets a key in this layer.
    Name,
    /// The key that switches it in this layer.
    Key,
    /// Its members: a knob, its function and its screen, each added with Member +.
    Members,
    /// What it will be, and Done.
    Done,
}

/// The answers of the group wizard, for the panel and the layer that were on when it started.
#[derive(Debug, Clone, PartialEq)]
pub(in crate::ui) struct GroupWizard {
    pub panel: String,
    pub layer: Option<String>,
    /// The group being changed; its name stays.
    pub changing: Option<String>,
    pub step: GroupStep,
    pub name: String,
    /// The key in this layer: module and control.
    pub key: Option<(String, String)>,
    pub members: Vec<Member>,
    /// The knob of the member being added, before its screen.
    pub knob: Option<(String, String)>,
    /// The function of the member being added.
    pub function: RadioFunction,
    /// Why the last answer was refused.
    pub note: String,
}

impl GroupWizard {
    /// Its questions: a group being changed keeps its name.
    pub fn steps(&self) -> &'static [GroupStep] {
        if self.changing.is_some() {
            &[GroupStep::Key, GroupStep::Members, GroupStep::Done]
        } else {
            &[GroupStep::Name, GroupStep::Key, GroupStep::Members, GroupStep::Done]
        }
    }
}

/// The panel file with the wizard's group in it: its key in the wizard's layer, and its members in
/// place of those it had. Through the file's own rules (`set_group`, `add_member`), so the wizard
/// can make nothing the window could not; the reason (a text key) when one refuses.
pub(in crate::ui) fn with_group(config: &SurfaceConfig, w: &GroupWizard) -> Result<SurfaceConfig, &'static str> {
    let Some((module, control)) = w.key.as_ref() else { return Err("screen_group_wizard_no_key") };
    let mut c = config.clone();
    if let Some(g) = c.groups.iter_mut().find(|g| g.name == w.name) {
        g.members.clear();
    }
    if !c.set_group(w.layer.as_deref(), &w.name, module, control) {
        return Err("screen_layer_on_the_way");
    }
    for m in &w.members {
        if !c.add_member(&w.name, &m.knob_module, &m.knob, &m.screen_module, &m.screen, m.function) {
            return Err("screen_member_refused");
        }
    }
    Ok(c)
}

impl SdrRemoteApp {
    /// Starts the wizard on the panel and the layer that are on: a new group (`changing` None), or
    /// one of them changed, at its first question or (`at_members`, its Member + button) at its
    /// members. Whatever else was being learned stops, and a PTT is let go.
    pub(in crate::ui) fn surface_group_wizard_start(&mut self, changing: Option<String>, at_members: bool) {
        if !self.surface_wizard_free() || self.surface_carousel_wizard.is_some() || self.surface_group_wizard.is_some() {
            return;
        }
        let panel = self.surface_shown_panel.clone();
        let layer = self.surface_shown_layer();
        let mut w = GroupWizard {
            panel: panel.clone(),
            layer: layer.clone(),
            changing: changing.clone(),
            step: GroupStep::Name,
            name: changing.clone().unwrap_or_default(),
            key: None,
            members: Vec::new(),
            knob: None,
            function: self.surface_learn_action,
            note: String::new(),
        };
        if let Some(g) = changing.as_deref().and_then(|n| self.surface_config.group_named(n)) {
            w.key = g.keys.iter().find(|k| k.layer == layer).map(|k| (k.module.clone(), k.control.clone()));
            w.members = g.members.clone();
        }
        w.step = if at_members && w.key.is_some() { GroupStep::Members } else { w.steps()[0] };
        log::info!("Surface: the group wizard started on {panel} in {} ({})", layer.as_deref().unwrap_or("the base"), changing.as_deref().unwrap_or("a new one"));
        self.surface_stop_waiting("learning started");
        self.surface_group_removing = None;
        self.surface_group_wizard = Some(w);
    }

    /// Each frame, before the panels' input: another panel or layer on stops it, for its answers
    /// are for the one it started on.
    pub(in crate::ui) fn surface_group_wizard_still_here(&mut self) {
        let Some(w) = self.surface_group_wizard.as_ref() else { return };
        if w.panel != self.surface_shown_panel {
            self.surface_group_wizard_cancel("the panel window shows another panel");
        } else if w.layer != self.surface_shown_layer() {
            self.surface_group_wizard_cancel("another layer is on");
        }
    }

    /// Cancel, Escape, the window closed, its module gone, or another panel or layer: nothing
    /// changed.
    pub(in crate::ui) fn surface_group_wizard_cancel(&mut self, why: &str) {
        if self.surface_group_wizard.take().is_some() {
            log::info!("Surface: the group wizard stopped ({why}), nothing changed");
        }
    }

    fn surface_group_wizard_set(&mut self, set: impl FnOnce(&mut GroupWizard)) {
        if let Some(w) = self.surface_group_wizard.as_mut() {
            w.note.clear();
            set(w);
        }
    }

    fn surface_group_wizard_refuse(&mut self, why: String) {
        if let Some(w) = self.surface_group_wizard.as_mut() {
            w.note = why;
        }
    }

    /// A press or a turn on the panel, or a click in the drawing, while the wizard runs: the answer
    /// to the question it is at, else nothing. Every input goes here while it runs, so a press
    /// switches nothing and transmits nothing.
    pub(in crate::ui) fn surface_group_wizard_take(&mut self, serial: &str, control: &str, value: InputValue) {
        let Some(w) = self.surface_group_wizard.clone() else { return };
        if value == InputValue::Press(false) {
            return;
        }
        if self.surface_panel(serial) != w.panel {
            return self.surface_group_wizard_refuse(rust_i18n::t!("screen_other_panel").to_string());
        }
        match w.step {
            GroupStep::Key => {
                if value != InputValue::Press(true) {
                    return self.surface_group_wizard_refuse(rust_i18n::t!("screen_group_key_hint").to_string());
                }
                if self.surface_config.is_list_place(serial, control, w.layer.as_deref()) {
                    return self.surface_group_wizard_refuse(rust_i18n::t!("screen_place_functions_only").to_string());
                }
                let mut trial = self.surface_config.clone();
                if trial.set_group(w.layer.as_deref(), &w.name, serial, control) {
                    self.surface_group_wizard_set(|w| w.key = Some((serial.to_string(), control.to_string())));
                } else {
                    let why = self.surface_key_refused(serial, control);
                    self.surface_group_wizard_refuse(why);
                }
            }
            GroupStep::Members => {
                // A place of a swipe list takes only a function: a member's knob or screen there
                // would move with a swipe.
                if self.surface_config.is_list_place(serial, control, w.layer.as_deref()) {
                    return self.surface_group_wizard_refuse(rust_i18n::t!("screen_place_functions_only").to_string());
                }
                if matches!(value, InputValue::Relative(_)) {
                    return self.surface_group_wizard_set(|w| w.knob = Some((serial.to_string(), control.to_string())));
                }
                let Some((knob_module, knob)) = w.knob.clone() else {
                    return self.surface_group_wizard_refuse(rust_i18n::t!("screen_member_knob_hint").to_string());
                };
                let Some(screen) = self.module_of(serial).and_then(|m| screen_of(m, control)).filter(|_| value == InputValue::Press(true)) else {
                    return self.surface_group_wizard_refuse(rust_i18n::t!("screen_member_screen_hint").to_string());
                };
                if !w.function.accepts(ControlKind::Relative) {
                    return self.surface_group_wizard_refuse(rust_i18n::t!("screen_member_needs_turn").to_string());
                }
                if self.surface_panel(&knob_module) != w.panel {
                    return self.surface_group_wizard_refuse(rust_i18n::t!("screen_other_panel").to_string());
                }
                // Tried in the file as Done would make it; the member list as the file then has it
                // (one learned again keeps its place).
                let mut trial = w.clone();
                trial.members.push(Member { knob_module, knob, screen_module: serial.to_string(), screen, function: w.function });
                match with_group(&self.surface_config, &trial) {
                    Ok(c) => {
                        let members = c.group_named(&w.name).map(|g| g.members.clone()).unwrap_or_default();
                        self.surface_group_wizard_set(|w| {
                            w.members = members;
                            w.knob = None;
                        });
                    }
                    Err(why) => self.surface_group_wizard_refuse(rust_i18n::t!(why).to_string()),
                }
            }
            GroupStep::Name | GroupStep::Done => {}
        }
    }

    /// A click in the drawing while the wizard runs: on a turning control a turn, else a press.
    pub(in crate::ui) fn surface_group_wizard_click(&mut self, serial: &str, control: &str) -> bool {
        if self.surface_group_wizard.is_none() {
            return false;
        }
        let value = if turns(control) { InputValue::Relative(1) } else { InputValue::Press(true) };
        self.surface_group_wizard_take(serial, control, value);
        true
    }

    /// Whether the question it is at is answered; else the reason.
    fn surface_group_wizard_answered(&self, w: &GroupWizard) -> Result<(), &'static str> {
        match w.step {
            GroupStep::Name => {
                let name = w.name.trim();
                if !SurfaceConfig::layer_name_fits(name) {
                    Err("screen_layer_name_bad")
                } else if self.surface_config.group_of_other_panel(name, &w.panel, &|m| self.surface_panel_known(m)) {
                    Err("screen_other_panel")
                } else {
                    Ok(())
                }
            }
            GroupStep::Key if w.key.is_none() => Err("screen_group_wizard_no_key"),
            _ => Ok(()),
        }
    }

    pub(in crate::ui) fn surface_group_wizard_next(&mut self) {
        let Some(w) = self.surface_group_wizard.clone() else { return };
        if let Err(why) = self.surface_group_wizard_answered(&w) {
            return self.surface_group_wizard_refuse(rust_i18n::t!(why).to_string());
        }
        let steps = w.steps();
        let at = steps.iter().position(|s| *s == w.step).unwrap_or(0);
        if let Some(next) = steps.get(at + 1).copied() {
            self.surface_group_wizard_set(|w| {
                // An existing group of this panel named here: its key in this layer and its members.
                if w.step == GroupStep::Name {
                    w.name = w.name.trim().to_string();
                }
                w.step = next;
            });
            if w.step == GroupStep::Name {
                let name = w.name.trim().to_string();
                if let Some(g) = self.surface_config.group_named(&name).cloned() {
                    self.surface_group_wizard_set(|w| {
                        w.key = g.keys.iter().find(|k| k.layer == w.layer).map(|k| (k.module.clone(), k.control.clone()));
                        w.members = g.members.clone();
                    });
                }
            }
        }
    }

    pub(in crate::ui) fn surface_group_wizard_back(&mut self) {
        let Some(w) = self.surface_group_wizard.as_ref() else { return };
        let steps = w.steps();
        let at = steps.iter().position(|s| *s == w.step).unwrap_or(0);
        if at > 0 {
            let back = steps[at - 1];
            self.surface_group_wizard_set(|w| {
                w.step = back;
                w.knob = None;
            });
        }
    }

    /// Done: the group into the file, as a control learned in the panel window is, and the wizard ends. A
    /// change that would take a layer its last way in is asked first, without the wizard.
    pub(in crate::ui) fn surface_group_wizard_done(&mut self) {
        let Some(w) = self.surface_group_wizard.clone() else { return };
        if !self.surface_wizard_free() {
            return;
        }
        match with_group(&self.surface_config, &w) {
            Ok(after) => {
                self.surface_group_wizard = None;
                let (m, c) = w.key.clone().unwrap_or_default();
                let what = format!(
                    "group {} in {}: key {m} {c}, {} members (the group wizard)",
                    w.name,
                    w.layer.as_deref().unwrap_or("the base"),
                    w.members.len()
                );
                self.surface_window_cut(WindowCut::Learned { after: Box::new(after), what });
            }
            Err(why) => self.surface_group_wizard_refuse(rust_i18n::t!(why).to_string()),
        }
    }

    /// A whole group taken away, after its question: its keys in every layer and its members.
    pub(in crate::ui) fn surface_remove_group(&mut self, name: &str) {
        self.surface_group_removing = None;
        let Some(i) = self.surface_config.groups.iter().position(|g| g.name == name) else { return };
        self.surface_config.remove_group(i);
        self.save_surface_config();
        self.surface_release_ptt("mapping changed");
        log::info!("Surface: group {name} taken away with its keys and members");
    }

    /// The groups of the panel in the layer that is on, each with Member +, Change and Remove (which
    /// asks first), and a new group; or the wizard, when it runs.
    pub(in crate::ui) fn render_groups(&mut self, ui: &mut egui::Ui, panel: &str) {
        if self.surface_group_wizard.is_some() {
            return self.render_group_wizard(ui);
        }
        let layer = self.surface_shown_layer();
        let free = self.surface_wizard_free() && self.surface_carousel_wizard.is_none() && !self.surface_waits_to_learn();
        let groups: Vec<(String, usize)> = self
            .surface_config
            .groups
            .iter()
            .filter(|g| g.keys.iter().any(|k| k.layer == layer && self.surface_panel(&k.module) == panel))
            .map(|g| (g.name.clone(), g.members.len()))
            .collect();
        let mut start: Option<(Option<String>, bool)> = None;
        let mut remove: Option<String> = None;
        super::super::helpers::fold_by_id(ui, egui::Id::new("panel_window_groups"), false, rust_i18n::t!("screen_window_groups").to_string(), |ui| {
            for (name, members) in &groups {
                ui.horizontal_wrapped(|ui| {
                    ui.label(super::look::emphasis(ui, name.clone()));
                    ui.label(rust_i18n::t!("screen_group_members", n = members).to_string());
                    if ui.add_enabled(free, egui::Button::new(rust_i18n::t!("screen_member_add").to_string()).small()).clicked() {
                        start = Some((Some(name.clone()), true));
                    }
                    if ui.add_enabled(free, egui::Button::new(rust_i18n::t!("screen_group_change").to_string()).small()).clicked() {
                        start = Some((Some(name.clone()), false));
                    }
                    if self.surface_group_removing.as_deref() == Some(name.as_str()) {
                        ui.label(rust_i18n::t!("screen_group_remove_ask", name = name).to_string());
                        if ui.small_button(rust_i18n::t!("screen_yes").to_string()).clicked() {
                            remove = Some(name.clone());
                        }
                        if ui.small_button(rust_i18n::t!("screen_no").to_string()).clicked() {
                            self.surface_group_removing = None;
                        }
                    } else if ui.add_enabled(free, egui::Button::new(rust_i18n::t!("screen_group_remove").to_string()).small()).clicked() {
                        self.surface_group_removing = Some(name.clone());
                    }
                });
            }
            if groups.is_empty() {
                ui.label(egui::RichText::new(rust_i18n::t!("screen_window_no_groups").to_string()).weak());
            }
            if ui.add_enabled(free && !self.surface_modules.is_empty(), egui::Button::new(rust_i18n::t!("screen_group_wizard_add").to_string())).clicked() {
                start = Some((None, false));
            }
        });
        if let Some(name) = remove {
            self.surface_remove_group(&name);
        }
        if let Some((changing, at_members)) = start {
            self.surface_group_wizard_start(changing, at_members);
        }
    }

    /// The wizard's question, its answers and Back, Cancel, Next or Done.
    fn render_group_wizard(&mut self, ui: &mut egui::Ui) {
        let Some(w) = self.surface_group_wizard.clone() else { return };
        let steps = w.steps();
        let at = steps.iter().position(|s| *s == w.step).unwrap_or(0);
        let frame = sdr_remote_theme::group(ui);
        frame.show(ui, |ui| {
            let title = if w.changing.is_some() { "screen_group_wizard_title_change" } else { "screen_group_wizard_title_add" };
            let base = rust_i18n::t!("screen_layer_base").to_string();
            ui.label(super::look::heading(format!("{} ({}/{}), {}", rust_i18n::t!(title), at + 1, steps.len(), w.layer.as_deref().unwrap_or(&base))));
            let question = match w.step {
                GroupStep::Name => "screen_group_wizard_q_name",
                GroupStep::Key => "screen_group_wizard_q_key",
                GroupStep::Members => "screen_group_wizard_q_members",
                GroupStep::Done => "screen_wizard_q_done",
            };
            ui.label(super::look::question(rust_i18n::t!(question)));
            match w.step {
                GroupStep::Name => {
                    let mut name = w.name.clone();
                    if ui.add(egui::TextEdit::singleline(&mut name).desired_width(120.0).hint_text(rust_i18n::t!("screen_group_new").to_string())).changed() {
                        self.surface_group_wizard_set(|w| w.name = name);
                    }
                }
                GroupStep::Key => {
                    let shown = w.key.as_ref().map_or("-".to_string(), |(m, c)| format!("{} {}", self.module_shown(m), control_shown(c)));
                    ui.label(super::look::emphasis(ui, shown));
                }
                GroupStep::Members => self.render_group_wizard_members(ui, &w),
                GroupStep::Done => self.render_group_wizard_summary(ui, &w),
            }
            if !w.note.is_empty() {
                ui.label(super::look::note(w.note.clone()));
            }
            let free = self.surface_wizard_free();
            ui.horizontal(|ui| {
                if at > 0 && ui.add_enabled(free, egui::Button::new(rust_i18n::t!("screen_wizard_back").to_string())).clicked() {
                    self.surface_group_wizard_back();
                }
                if ui.button(rust_i18n::t!("screen_cancel").to_string()).clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    self.surface_group_wizard_cancel("cancelled");
                    return;
                }
                if w.step == GroupStep::Done {
                    if ui.add_enabled(free, egui::Button::new(rust_i18n::t!("screen_wizard_done").to_string())).clicked() {
                        self.surface_group_wizard_done();
                    }
                } else if ui.add_enabled(free, egui::Button::new(rust_i18n::t!("screen_wizard_next").to_string())).clicked() {
                    self.surface_group_wizard_next();
                }
            });
        });
    }

    /// The members so far, each with X; then the function of the next one and what it waits for.
    fn render_group_wizard_members(&mut self, ui: &mut egui::Ui, w: &GroupWizard) {
        let mut remove = None;
        for (i, m) in w.members.iter().enumerate() {
            ui.horizontal(|ui| {
                ui.label(format!("{} {}", self.module_shown(&m.knob_module), control_shown(&m.knob)));
                ui.label(super::look::emphasis(ui, self.radio_named(m.function.label())));
                ui.label(format!("{} {}", rust_i18n::t!("screen_show_on"), control_shown(&m.screen)));
                if ui.small_button("X").clicked() {
                    remove = Some(i);
                }
            });
        }
        if let Some(i) = remove {
            self.surface_group_wizard_set(|w| {
                w.members.remove(i);
            });
        }
        let mut f = w.function;
        ui.horizontal(|ui| {
            ui.label(rust_i18n::t!("screen_member_add").to_string());
            let names = self.radio_names();
            egui::ComboBox::from_id_salt("group_wizard_function").selected_text(self.radio_named(f.label())).width(240.0).show_ui(ui, |ui| {
                Self::render_midi_action_picker(ui, &mut f, names, true);
            });
        });
        if f != w.function {
            self.surface_group_wizard_set(|w| w.function = f);
        }
        let hint = match &w.knob {
            None => rust_i18n::t!("screen_member_knob_hint").to_string(),
            Some((m, c)) => format!("{} {}: {}", self.module_shown(m), control_shown(c), rust_i18n::t!("screen_member_screen_hint")),
        };
        ui.label(hint);
    }

    fn render_group_wizard_summary(&mut self, ui: &mut egui::Ui, w: &GroupWizard) {
        let (m, c) = w.key.clone().unwrap_or_default();
        ui.label(rust_i18n::t!("screen_group_wizard_summary", name = w.name, key = format!("{} {}", self.module_shown(&m), control_shown(&c)), n = w.members.len()).to_string());
    }
}
