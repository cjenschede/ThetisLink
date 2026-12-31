// SPDX-License-Identifier: GPL-2.0-or-later
//! Control surfaces in the client: learning a control and the screen that shows it, the layers, the
//! PTT of a surface key, and the section on the MIDI tab. Shared in `sdr_remote_logic`: what an
//! input does (`panel_input`), what goes to the modules (`panel_output`), what a screen shows
//! (`panel_look`), the colours of the LEDs (`panel_leds`) and a step of a turning control
//! (`panel_step`). The USB side is `crate::surface`, the bytes and the file format are in
//! `sdr_remote_surface`.

use std::time::{Duration, Instant};

use super::*;
use crate::surface_render::ScreenContent;
use sdr_remote_logic::panel_frame::{self, PanelFrameHost};
use sdr_remote_logic::panel_input::{screen_of, PanelHost, PanelMemory};
#[cfg(test)]
use sdr_remote_logic::panel_input;
use sdr_remote_logic::panel_look::*;
use sdr_remote_logic::panel_output::{self, PanelOutput};
use sdr_remote_logic::panel_ptt::surface_ptt_latches;
use sdr_remote_logic::ptt_intent::PttSource;
use sdr_remote_surface::mapping::{parent, Act, Mapping, Slot, SurfaceConfig, View, FILE_BASE};
use sdr_remote_surface::Receiver;
use sdr_remote_surface::masterhub::{Module, DEVICE};
use sdr_remote_surface::{ControlKind, InputValue, RadioFunction};

/// Half the blink of a key to choose in a layer being set up, on and off.
#[cfg(test)]
pub(super) use sdr_remote_logic::radio_state::BLINK_HALF_MS;
/// Three presses of a dial's press within this start learning a PTT on it.
const DIAL_CLICKS_WITHIN: Duration = Duration::from_secs(2);
/// How long the dial waits for the PTT key to learn.
const DIAL_LEARN_FOR: Duration = Duration::from_secs(10);
/// How long the dial says what was learned, or that nothing was.
const DIAL_NOTE_FOR: Duration = Duration::from_secs(2);
/// The lines of one block of a panel's assignments, by their places in the file: mappings, group keys (the
/// group's and the key's), and layer keys.
struct TableRows {
    mappings: Vec<usize>,
    group_keys: Vec<(usize, usize)>,
    layer_keys: Vec<usize>,
}

impl TableRows {
    fn is_empty(&self) -> bool {
        self.mappings.is_empty() && self.group_keys.is_empty() && self.layer_keys.is_empty()
    }
}

/// An inverse text being typed, and the mapping it is for.
pub(super) struct InverseEdit {
    layer: Option<String>,
    module: String,
    control: String,
    function: RadioFunction,
    pub(super) text: String,
}

impl InverseEdit {
    pub(super) fn of(m: &Mapping) -> Self {
        Self { layer: m.layer.clone(), module: m.module.clone(), control: m.control.clone(), function: m.function, text: m.inverse.clone().unwrap_or_default() }
    }

    fn is_for(&self, m: &Mapping) -> bool {
        self.same_mapping(&Self::of(m))
    }

    /// Whether its mapping is still there, with the same function.
    fn stands(&self, config: &SurfaceConfig) -> bool {
        config.mappings.iter().any(|m| self.is_for(m))
    }

    /// Whether the two are typed for the same mapping, whatever their text: the one comparison,
    /// `is_for` goes by it too.
    fn same_mapping(&self, other: &InverseEdit) -> bool {
        self.layer == other.layer && self.module == other.module && self.control == other.control && self.function == other.function
    }

    /// The text being typed in one place, taken while its mapping stands: the one rule for the
    /// list and the drawing.
    fn take_standing(edit: &mut Option<InverseEdit>, config: &SurfaceConfig) -> Option<InverseEdit> {
        edit.take().filter(|e| e.stands(config))
    }
}

/// What an input does while a dial learns. `own_press`: it is that dial's own press; `ptt`: a
/// press on a control that is a PTT in the active layer.
#[derive(Debug, PartialEq)]
enum DialLearnStep {
    /// A release: as always, so a held PTT lets go.
    Pass,
    /// The dial's own press: learning stops, nothing learned.
    Stop,
    /// Anything else: nothing.
    Ignore,
    /// This PTT becomes the dial's press; the press itself does not transmit.
    Learn(RadioFunction),
}

fn dial_learn_step(own_press: bool, value: InputValue, ptt: Option<RadioFunction>) -> DialLearnStep {
    match value {
        InputValue::Press(false) => DialLearnStep::Pass,
        InputValue::Press(true) if own_press => DialLearnStep::Stop,
        InputValue::Press(true) => ptt.filter(|f| f.ptt_target().is_some()).map_or(DialLearnStep::Ignore, DialLearnStep::Learn),
        InputValue::Absolute(_) | InputValue::Relative(_) => DialLearnStep::Ignore,
    }
}

/// What the next press is learned as: the key of a new layer, or a swap key between two pages
/// of the base.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum LearningKey {
    Layer(String),
    Swap(String, String),
}

/// Whether presses of a dial's press count toward learning: only while it is a PTT or does
/// nothing in the active layer, so a layer key or a group key on it is never replaced.
fn dial_press_learns(slot: Option<&Slot>) -> bool {
    match slot {
        None => true,
        Some(Slot::Function(f)) => f.ptt_target().is_some(),
        Some(Slot::LayerKey(_)) | Some(Slot::Swap(..)) | Some(Slot::Group(_)) | Some(Slot::CarouselTurn) | Some(Slot::CarouselSwitch) => false,
    }
}

/// A press of a dial's press at `now`: whether it is the third within `DIAL_CLICKS_WITHIN`,
/// which starts learning. The count starts again after that.
fn dial_clicks(clicks: &mut Vec<Instant>, now: Instant) -> bool {
    clicks.retain(|t| now.duration_since(*t) < DIAL_CLICKS_WITHIN);
    clicks.push(now);
    if clicks.len() >= 3 {
        clicks.clear();
        true
    } else {
        false
    }
}

/// The whole seconds learning on the dial has left (rounded up), `None` once it is over.
fn dial_learn_left(started: Instant, now: Instant) -> Option<u64> {
    let gone = now.duration_since(started);
    (gone < DIAL_LEARN_FOR).then(|| (DIAL_LEARN_FOR - gone).as_secs_f32().ceil() as u64)
}

/// What a key clicked in the drawing becomes for a carousel.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum CarouselPick {
    /// The screen it shows on.
    Show,
    /// The key that switches it.
    Switch,
}

/// What a user sees for a control (counted from 0 in the file and the log): its kind and its
/// number from 1, "Key 1", "Knob 2 press", "Zone 3"; the dial, its press and the swipe by their
/// name. The one rule for the panel window and the wizard; the file and the log keep the
/// control as it is. One that is none of these is shown as it is.
pub(in crate::ui) fn control_shown(control: &str) -> String {
    let kind = control.trim_end_matches(|c: char| c.is_ascii_digit());
    let n = control[kind.len()..].parse::<usize>().ok().map(|n| n + 1);
    let key = match (kind, n) {
        ("key", Some(_)) => "screen_control_key",
        ("knob", Some(_)) => "screen_control_knob",
        ("knobpress", Some(_)) => "screen_control_knob_press",
        ("fader", Some(_)) => "screen_control_fader",
        ("roller", Some(_)) => "screen_control_roller",
        ("button", Some(_)) => "screen_control_button",
        ("strip", Some(_)) => "screen_control_zone",
        ("dial", None) => "screen_control_dial",
        ("dialpress", None) => "screen_control_dial_press",
        ("swipe", None) => "screen_control_swipe",
        _ => return control.to_string(),
    };
    rust_i18n::t!(key, n = n.unwrap_or(0)).to_string()
}

/// A panel's heading in the file: "MasterHub", or a panel of its own by its kind and its serial,
/// for the file names the serial (on screen `panel_title`).
fn panel_heading_in_file(panel: &str) -> String {
    match panel.split_once(':').and_then(|(device, serial)| Module::own_panel_of(device).map(|m| (m, serial))) {
        Some((module, serial)) => format!("{} {serial}", module.name()),
        None => "MasterHub".to_string(),
    }
}

/// The letter of the `i`th of two or more modules of one kind, in the order of their serials: A, B,
/// and so on. Letters and not numbers, for the controls carry numbers already.
fn module_letter(i: usize) -> String {
    u8::try_from(i).ok().filter(|i| *i < 26).map_or_else(|| (i + 1).to_string(), |i| char::from(b'A' + i).to_string())
}

/// A change in the panel window that can take a layer its last way there (`SurfaceConfig::reachable`).
#[derive(Debug, Clone, PartialEq)]
pub(super) enum WindowCut {
    /// A carousel set to a knob (or none) and a list of stops.
    Carousel { serial: String, knob: Option<String>, list: Vec<String> },
    /// A layer or swap key taken away, by its place among the layer keys.
    LayerKey(usize),
    /// The back key of a layer taken away.
    BackKey(String),
    /// A layer removed with what is under it (its remove button): its keys, its stops and its back
    /// key go too, which can be the way into a layer above it.
    RemoveLayer(String),
    /// The choices made for a layer being set up, saved: an empty one can take a key kept from
    /// above, so a way into a layer under it. Worked out from the choices as they are when made.
    SetUp(String),
    /// A control learned in the panel window, which can take what the control did before, a layer key too:
    /// the panel file as it is then, and what was learned, for the log.
    Learned { after: Box<SurfaceConfig>, what: String },
}

/// A change held as a question, for the panel the window showed when it was asked: the file it was
/// asked about, the layers the change would strand, and those that "remove too" takes away (each
/// of those with what is under it). `by_wizard`: asked by the wizard's Done or Remove, so its
/// answer is the wizard's too (`surface_wizard_waits`).
#[derive(Debug, Clone, PartialEq)]
pub(super) struct CutAsk {
    pub cut: WindowCut,
    pub panel: String,
    pub before: SurfaceConfig,
    pub stranded: Vec<String>,
    pub removed: Vec<String>,
    pub by_wizard: bool,
}

/// The answers to a held change.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum CutAnswer {
    RemoveToo,
    OnlyTheChange,
    Cancel,
}

/// The number a user sees for place `n` of a swipe list (counted from 0 in the file): the one rule
/// for the drawing's row and the wizard.
pub(super) fn place_number_shown(n: usize) -> usize {
    n + 1
}

/// The chips of a carousel's row: each stop with its spot in the list, counted from 1. A stop is
/// its spot, not a place of a knob, so this is not `place_number_shown`.
pub(in crate::ui) fn carousel_stop_chips(stops: &[String]) -> Vec<String> {
    stops.iter().enumerate().map(|(i, stop)| format!("{} {stop}", i + 1)).collect()
}

/// The layers in the order of their tree: each layer, then the layers under it, then the next.
/// By name part, so "A-x" does not land between "A" and "A/1".
fn layer_order(mut layers: Vec<String>) -> Vec<String> {
    layers.sort_by(|a, b| a.split('/').cmp(b.split('/')));
    layers
}

pub(super) fn surface_file() -> Option<std::path::PathBuf> {
    std::env::current_exe().ok().map(|exe| exe.with_file_name(super::config::per_profile_file(FILE_BASE, "conf")))
}


/// `text` in a file next to `path` named `name` (without `.conf`), where nothing is written over:
/// with a number after it when that name has another text, and the one there when it has this one.
fn copy_beside(path: &std::path::Path, name: &str, text: &[u8]) -> std::io::Result<std::path::PathBuf> {
    for n in 1..100 {
        let copy = path.with_file_name(if n == 1 { format!("{name}.conf") } else { format!("{name}-{n}.conf") });
        if !copy.exists() {
            std::fs::write(&copy, text)?;
            return Ok(copy);
        }
        if std::fs::read(&copy).is_ok_and(|there| there == text) {
            return Ok(copy);
        }
    }
    Err(std::io::Error::other("every name for a copy is taken"))
}

/// A copy of the panel file at `path`, whose `text` has lines this build does not know (another build
/// wrote them), before a save leaves them out. Named after the moment the file was written, so a
/// next start with the same file makes no second one; another file of the same second gets a
/// number after it.
fn keep_copy(path: &std::path::Path, text: &[u8]) -> std::io::Result<std::path::PathBuf> {
    let written: chrono::DateTime<chrono::Local> = std::fs::metadata(path)?.modified()?.into();
    let name = path.file_stem().unwrap_or_default().to_string_lossy();
    copy_beside(path, &format!("{name}-with-lines-not-read-{}", written.format("%Y-%m-%d-%H%M%S")), text)
}

/// The panel file replaced by `new`. The file there may have what `new` leaves out: lines this build
/// does not know, or all of it when it could not be read at the start (`unread`). Then only once
/// there is a copy of it, else it stays as it is. `new` is first written whole next to it, so a write
/// that fails halfway leaves the old one. The copy, when one was made.
fn replace_surface_file(path: &std::path::Path, new: &str, unread: bool) -> std::io::Result<Option<std::path::PathBuf>> {
    let copy = match std::fs::read(path) {
        Ok(there) if unread || std::str::from_utf8(&there).map_or(true, |text| !SurfaceConfig::parse(text).1.is_empty()) => {
            Some(keep_copy(path, &there).map_err(|e| std::io::Error::new(e.kind(), format!("not all of it was read, and no copy could be made: {e}")))?)
        }
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(std::io::Error::new(e.kind(), format!("the one there could not be read: {e}"))),
        _ => None,
    };
    let whole = path.with_extension("conf.new");
    let written = std::fs::File::create(&whole).and_then(|mut file| {
        std::io::Write::write_all(&mut file, new.as_bytes())?;
        file.sync_all()
    });
    written.and_then(|()| std::fs::rename(&whole, path)).map(|()| copy).inspect_err(|_| {
        let _ = std::fs::remove_file(&whole);
    })
}

/// The next choice for a blinking key in a layer being set up: the first press keeps it, the
/// next leaves it empty, the next keeps it again.
fn next_choice(now: Option<bool>) -> bool {
    !now.unwrap_or(false)
}

/// A slider in percent with its name before it: whether the value changed, and whether it rests, the
/// moment to save it.
fn percent_slider(ui: &mut egui::Ui, name: &str, hover: &str, percent: &mut u8, range: std::ops::RangeInclusive<u8>) -> (bool, bool) {
    ui.horizontal(|ui| {
        ui.label(name);
        let resp = ui.add(egui::Slider::new(percent, range.clone()).suffix(" %")).on_hover_text(hover);
        let scrolled = super::helpers::slider_wheel(ui, &resp, percent, range, 5.0);
        (resp.changed() || scrolled, scrolled || resp.drag_stopped() || resp.lost_focus() || (resp.changed() && !resp.dragged()))
    })
    .inner
}

/// A turn of a knob ends when no click came for this long: the clicks of one turn come closer
/// together than this.
pub(crate) const ADDING_TURN_ENDS: Duration = Duration::from_millis(400);

/// The rest of the turn that put a layer in a carousel, taken until the knob rests.
pub(crate) struct AddingTurn {
    serial: String,
    control: String,
    /// The last click taken.
    pub(crate) at: Instant,
    taken: u32,
    longest_gap: Duration,
}

/// The desktop as the front-end whose panels show what `panel_look` says.
impl PanelView for SdrRemoteApp {
    fn panel_config(&self) -> &SurfaceConfig {
        &self.surface_config
    }
    fn panel_modules(&self) -> &[(String, Module, bool)] {
        &self.surface_modules
    }
    fn surface_layer_of_panel(&self, panel: &str) -> Option<String> {
        self.surface_layers.get(panel).cloned()
    }
    fn panel_groups_on(&self) -> &sdr_remote_surface::mapping::GroupsOn {
        &self.surface_groups_on
    }
    fn icon(&self, f: RadioFunction) -> Option<std::sync::Arc<sdr_remote_surface::screen::Icon>> {
        self.surface_icons.get(f)
    }
    fn icon_named(&self, text: &str) -> Option<std::sync::Arc<sdr_remote_surface::screen::Icon>> {
        self.surface_icons.get_named(text)
    }
    fn radio_names(&self) -> sdr_remote_logic::radio_names::RadioNames {
        SdrRemoteApp::radio_names(self)
    }
    fn not_available_text(&self) -> String {
        rust_i18n::t!("screen_not_available").to_string()
    }
    fn base_text(&self) -> String {
        rust_i18n::t!("screen_layer_base").to_string()
    }
    fn in_use_text(&self) -> String {
        rust_i18n::t!("screen_amplitec_in_use").to_string()
    }
    /// Each receiver's spectrum as its window has it, on its window's scale; the passband as its
    /// window draws it (RX2 on RX1's filter while the radio says none of its own). A VRX's only
    /// while its own spectrum is on: a panel does not ask for it. A Yaesu sends none.
    fn spectrum_of(&self, rx: Receiver) -> Option<sdr_remote_logic::panel_spectrum::SpectrumNow<'_>> {
        let none = match rx {
            Receiver::Vrx1 => !self.vrx1_high_res_spectrum,
            Receiver::Vrx2 => !self.vrx2_high_res_spectrum,
            Receiver::Rx1 | Receiver::Rx2 => false,
            Receiver::Radio1 | Receiver::Radio2 => true,
        };
        if none {
            return None;
        }
        let rx2_filter = if self.rx2_filter_low_hz != 0 || self.rx2_filter_high_hz != 0 {
            (self.rx2_filter_low_hz, self.rx2_filter_high_hz)
        } else {
            (self.filter_low_hz, self.filter_high_hz)
        };
        // The marker at the radio's own frequency: the desktop's smoothed one only moves while its
        // window is drawn.
        let (spectrum, marker, filter, ref_db, range_db, contrast) = match rx {
            Receiver::Rx1 => (&self.rx1_spectrum, self.frequency_hz as f64, (self.filter_low_hz, self.filter_high_hz), self.spectrum_ref_db, self.spectrum_range_db, self.waterfall_contrast),
            Receiver::Rx2 => (&self.rx2_spectrum, self.rx2_frequency_hz as f64, rx2_filter, self.rx2_spectrum_ref_db, self.rx2_spectrum_range_db, self.rx2_waterfall_contrast),
            Receiver::Vrx1 => (&self.vrx1_spectrum, self.vrx1_freq_hz as f64, (self.vrx1_filter_low_hz, self.vrx1_filter_high_hz), self.vrx1_ref_db, self.vrx1_range_db, self.vrx1_wf_contrast),
            Receiver::Vrx2 => (&self.vrx2_spectrum, self.vrx2_freq_hz as f64, (self.vrx2_filter_low_hz, self.vrx2_filter_high_hz), self.vrx2_ref_db, self.vrx2_range_db, self.vrx2_wf_contrast),
            Receiver::Radio1 | Receiver::Radio2 => return None,
        };
        // The full-band row of the receiver's DDC (a VRX rides its RX's), while it is of now: as
        // the desktop's waterfall and the VRX's backdrop have it.
        let (live, bins, center_hz, span_hz) = match rx {
            Receiver::Rx1 | Receiver::Vrx1 => (self.full_row_live(self.full_row_at), &self.full_spectrum_bins, self.full_spectrum_center_hz, self.full_spectrum_span_hz),
            Receiver::Rx2 | Receiver::Vrx2 => (self.full_row_live(self.rx2_full_row_at), &self.rx2_full_spectrum_bins, self.rx2_full_spectrum_center_hz, self.rx2_full_spectrum_span_hz),
            Receiver::Radio1 | Receiver::Radio2 => return None,
        };
        let backdrop = live.then_some(sdr_remote_logic::panel_spectrum::Backdrop { bins, center_hz: f64::from(center_hz), span_hz: f64::from(span_hz) });
        Some(sdr_remote_logic::panel_spectrum::SpectrumNow {
            backdrop,
            sequence: spectrum.sequence(),
            bins: spectrum.bins(),
            center_hz: f64::from(spectrum.center_hz()),
            span_hz: f64::from(spectrum.span_hz()),
            marker_hz: marker as f64,
            filter_hz: (filter.0 as i32, filter.1 as i32),
            ref_db,
            range_db,
            contrast,
            fill: self.spectrum_fill_percent as f32 / 100.0,
            age: spectrum.age().unwrap_or(Duration::MAX),
        })
    }
}

impl PanelHost for SdrRemoteApp {
    fn panel_memory(&self) -> &PanelMemory {
        &self.surface_memory
    }
    fn panel_memory_mut(&mut self) -> &mut PanelMemory {
        &mut self.surface_memory
    }
    fn panel_setup_layer(&self, panel: &str) -> Option<String> {
        self.surface_setup_layer_of(panel)
    }
    fn panel_setup_candidates(&self, layer: &str, panel: &str) -> Vec<(String, String)> {
        self.surface_setup_candidates(layer, panel)
    }
    fn panel_choose(&mut self, module: String, screen: String) {
        let unit = (module, screen);
        let next = next_choice(self.surface_setup_choice.get(&unit).copied());
        self.surface_setup_choice.insert(unit, next);
    }
    fn panel_set_layer(&mut self, panel: &str, next: Option<String>) {
        self.surface_set_layer(panel, next, "");
    }
    fn panel_toggle_group(&mut self, name: &str) -> bool {
        self.surface_groups_on.toggle(&self.surface_config, name);
        self.surface_groups_on.is_on(name)
    }
    fn panel_switch_carousel(&mut self, module: &str) -> bool {
        let on = self.surface_config.switch_carousel(module);
        self.save_surface_config();
        on
    }
    fn panel_ptt(&mut self, target: u8, down: bool, available: bool) {
        self.surface_ptt(target, down, available);
    }
    fn panel_release_ptt(&mut self, why: &str) {
        self.surface_release_ptt(why);
    }
    fn panel_stop_tune(&mut self, why: &str) -> bool {
        let ours = self.thetis_tune_button.holds_ours();
        self.stop_own_tune(Instant::now());
        let still = self.thetis_tune_button.holds_ours();
        if ours && !still {
            log::info!("Surface: {why}, our TUNE stopped");
        }
        still
    }
    fn panel_setup_choice(&self, unit: &(String, String)) -> Option<bool> {
        self.surface_setup_choice.get(unit).copied()
    }
    fn panel_blink_from(&self) -> Instant {
        self.surface_blink_from
    }
    fn panel_dial_note(&self, serial: &str) -> Option<ScreenContent> {
        self.dial_learn_content(serial)
    }
    fn panel_send(&mut self, serial: &str, output: PanelOutput) -> u64 {
        self.surface.send(serial, output)
    }
    fn panel_shown(&self, serial: &str) -> u64 {
        self.surface.shown(serial)
    }
    fn panel_set_view(&mut self, module: &str, control: &str, layer: Option<&str>, view: View) {
        self.surface_config.set_view(layer, module, control, view);
        self.save_surface_config();
    }
}

impl PanelFrameHost for SdrRemoteApp {
    fn panel_modules_mut(&mut self) -> &mut Vec<(String, Module, bool)> {
        &mut self.surface_modules
    }
    fn panel_know(&mut self, serial: &str, module: Module) {
        self.surface_config.know(serial, module);
        // A module told can change which panel a line is of: a question asked before holds no more.
        if self.surface_cut_ask.take().is_some() {
            log::info!("Surface: the question about a change in the panel window dropped, a module came");
        }
    }
    #[cfg(windows)]
    fn panel_usb_ports(&self) -> Result<sdr_remote_logic::panel_base::Ports, String> {
        crate::surface_look::masterhub_ports()
    }
    fn panel_levels_mut(&mut self) -> &mut sdr_remote_logic::panel_levels::PanelLevels {
        &mut self.surface_levels
    }
    fn panel_groups_parts(&mut self) -> (&SurfaceConfig, &mut sdr_remote_surface::mapping::GroupsOn) {
        (&self.surface_config, &mut self.surface_groups_on)
    }
    fn panel_layers(&self) -> &std::collections::HashMap<String, String> {
        &self.surface_layers
    }
    fn panel_layers_mut(&mut self) -> &mut std::collections::HashMap<String, String> {
        &mut self.surface_layers
    }
    fn panel_ptt_on(&mut self) -> [bool; 3] {
        self.surface_ptt_on()
    }
    fn panel_setup_choices_mut(&mut self) -> &mut std::collections::HashMap<(String, String), bool> {
        &mut self.surface_setup_choice
    }
    fn panel_started_mut(&mut self) -> &mut std::collections::HashSet<String> {
        &mut self.surface_started
    }
    fn panel_screen_without_controls(&self) -> bool {
        self.screen_without_controls()
    }
    fn panel_input_seen(&mut self, serial: &str, control: &str, value: InputValue) {
        // As the user names it elsewhere in the window; the log keeps the serial and the control.
        self.surface_last_event = format!("{} {} {value:?}", self.module_shown(serial), control_shown(control));
    }
    fn panel_dial_learns(&mut self, serial: &str, control: &str, value: InputValue, counts: bool) -> bool {
        self.surface_dial_learn_input(serial, control, value, counts)
    }
    fn panel_learns(&mut self, serial: &str, physical: &str, control: &str, value: InputValue) -> bool {
        // The rest of a turn that put a layer in a carousel: it only ends when the knob rests.
        if let Some(turn) = &mut self.surface_adding_turn {
            let gap = turn.at.elapsed();
            if turn.serial == serial && turn.control == physical && matches!(value, InputValue::Relative(_)) && gap < ADDING_TURN_ENDS {
                turn.at = Instant::now();
                turn.taken += 1;
                turn.longest_gap = turn.longest_gap.max(gap);
                return true;
            }
            log::info!(
                "Surface: carousel adding turn ended: {} clicks taken, longest gap {} ms, then {} after {} ms",
                turn.taken,
                turn.longest_gap.as_millis(),
                if turn.serial == serial && turn.control == physical { "the same knob" } else { "another control" },
                gap.as_millis()
            );
            self.surface_adding_turn = None;
        }
        // A place of a swipe list takes only a function: a key into a layer, out of it or of a
        // group would move with a swipe. A key is learned on the knob itself, not the place
        // the list put on it.
        let keys = self.surface_learning_layer_key.is_some() || self.surface_learning_back.is_some();
        if keys && !self.surface_learning && self.surface_picking_display.is_none() && value != InputValue::Press(false) && self.surface_refuse_a_key_on_the_list(serial, physical) {
            return true;
        }
        if self.surface_group_wizard.is_some() {
            self.surface_group_wizard_take(serial, physical, value);
        } else if self.surface_picking_display.is_some() {
            self.surface_pick_display(serial, control, value);
        } else if self.surface_learning {
            self.surface_learn(serial, control, value);
        } else if self.surface_learning_layer_key.is_some() {
            self.surface_learn_layer_key(serial, physical, value);
        } else if self.surface_learning_back.is_some() {
            self.surface_learn_back_key(serial, physical, value);
        } else {
            return false;
        }
        true
    }
    fn panel_module_gone(&mut self, serial: &str) {
        if self.surface_dial_learn.as_ref().is_some_and(|(d, _)| d == serial) {
            log::info!("Surface: learning on the dial stopped, its module is gone");
            self.surface_dial_learn = None;
        }
        if self.surface_adding_turn.as_ref().is_some_and(|t| t.serial == serial) {
            self.end_adding_turn("its module is gone");
        }
        if self.surface_group_wizard.as_ref().is_some_and(|w| w.panel == self.surface_panel(serial)) {
            self.surface_group_wizard_cancel("a module of its panel is gone");
        }
        if self.surface_cut_ask.as_ref().is_some_and(|a| a.panel == self.surface_panel(serial)) {
            log::info!("Surface: the question about a change in the panel window dropped, a module of its panel is gone");
            self.surface_cut_ask = None;
        }
        // The carousel wizard of that module stops, as the learning on it does: what it set up is on
        // a module that is not here to show it, and nothing went into the file yet. The module whose
        // carousel it changes counts as well: today that is always the chosen one, but nothing
        // else would stop the wizard if a way to leave it without a chosen module came.
        if self.surface_carousel_wizard.as_ref().is_some_and(|w| w.module.as_deref() == Some(serial) || w.changing.as_deref() == Some(serial)) {
            self.surface_carousel_wizard_cancel("its module is gone");
        }
    }
    fn panel_layer_changed(&mut self, panel: &str, setup: Option<&str>) {
        if self.surface_dial_learn.take().is_some() {
            log::info!("Surface: learning on the dial stopped, the layer changed");
        }
        if setup.is_some() {
            // The window shows the panel whose keys are to be chosen.
            self.surface_shown_panel = panel.to_string();
        }
    }
}

impl SdrRemoteApp {
    /// The turn that put a layer in a carousel is over without a next input of it: its module went,
    /// or a screen without controls opened. Said once, as an input that ends it says it.
    pub(super) fn end_adding_turn(&mut self, why: &str) {
        if let Some(turn) = self.surface_adding_turn.take() {
            log::info!("Surface: carousel adding turn ended: {} clicks taken, longest gap {} ms, then {why}", turn.taken, turn.longest_gap.as_millis());
        }
    }

    /// The mapping file next to the config; empty when there is none yet. And whether there is one
    /// that could not be read (`surface_file_unread`).
    pub(super) fn load_surface_config() -> (SurfaceConfig, bool) {
        surface_file().map(|path| Self::read_surface_config(&path)).unwrap_or_default()
    }

    fn read_surface_config(path: &std::path::Path) -> (SurfaceConfig, bool) {
        match std::fs::read_to_string(path) {
            Ok(text) => {
                let (config, unread) = SurfaceConfig::parse(&text);
                if !unread.is_empty() {
                    match keep_copy(path, text.as_bytes()) {
                        Ok(copy) => log::warn!("Surface: {} lines not read, the next save leaves them out; the file as it is: {}", unread.len(), copy.display()),
                        Err(e) => log::warn!("Surface: {} lines not read, and no copy of the file: {e}", unread.len()),
                    }
                }
                for line in unread {
                    log::warn!("Surface: {} line not read, kept out: {line}", path.display());
                }
                log::info!("Surface: {} mappings from {}", config.mappings.len(), path.display());
                (config, false)
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Default::default(),
            Err(e) => {
                log::warn!("Surface: {} could not be read, the next save makes a copy of it first: {e}", path.display());
                (SurfaceConfig::default(), true)
            }
        }
    }

    pub(super) fn save_surface_config(&mut self) {
        // What a new start would read: a layer that went takes its `ready` with it.
        self.surface_config.drop_ready_without_layer();
        // A question about a change holds for the file it was asked about.
        self.surface_cut_ask = None;
        // Each panel's lines together under its heading.
        let mut panels = vec![DEVICE.to_string()];
        panels.extend(self.surface_panels().into_iter().filter(|p| p != DEVICE));
        // Every change is saved here: one that takes a set-up layer its last way in without the
        // question (`surface_window_cut`, `surface_hold_learned`) is a path that does not ask.
        {
            // The file as saved, read with what is known of the modules now: a module told since
            // changes both alike.
            let mut saved = self.surface_saved.clone();
            saved.known = self.surface_config.known.clone();
            // A layer allowed to go is of the panel it was asked for: the same name on another
            // panel is not.
            let allowed = |panel: &str, layer: &String| self.surface_cut_allowed.as_ref().is_some_and(|(p, ls)| p == panel && ls.contains(layer));
            let stranded: Vec<String> = panels
                .iter()
                .flat_map(|p| self.surface_stranded(p, &saved, &self.surface_config).into_iter().filter(|l| !allowed(p, l)).map(move |l| format!("{l} ({p})")))
                .collect();
            if !stranded.is_empty() {
                log::warn!("Surface: saved with {} no longer reached, and nothing asked", stranded.join(", "));
                debug_assert!(false, "a save took {stranded:?} their last way in without the question");
            }
        }
        self.surface_saved = self.surface_config.clone();
        let Some(path) = surface_file() else { return };
        let text = self.surface_config.to_text_by_panel(&panels, &|m| self.surface_panel_known(m), &panel_heading_in_file);
        match replace_surface_file(&path, &text, self.surface_file_unread) {
            Ok(copy) => {
                self.surface_file_unread = false;
                if let Some(copy) = copy {
                    log::info!("Surface: {} replaced; the file before, not read whole, is {}", path.display(), copy.display());
                }
            }
            Err(e) => log::warn!("Surface: {} could not be written: {e}", path.display()),
        }
    }

    fn module_of(&self, serial: &str) -> Option<Module> {
        self.surface_modules.iter().find(|m| m.0 == serial).map(|m| m.1)
    }

    /// A module or a panel as the user sees it: its kind, and a letter (`module_letter`) only when
    /// two or more of that kind are known, in the order of their serials; never the serial, which
    /// the file and the log keep. A panel of its own that is not plugged in is known by the device
    /// of its lines in the file, and counts with those of its kind that are; a MasterHub module that
    /// is not plugged in by its serial, for nothing else tells it from another.
    pub(in crate::ui) fn module_shown(&self, serial: &str) -> String {
        let away = || {
            let panel = sdr_remote_logic::panel_look::PanelView::surface_panel_known(self, serial)?;
            panel.split_once(':').and_then(|(device, _)| Module::own_panel_of(device))
        };
        let Some(kind) = self.module_of(serial).or_else(away) else { return serial.to_string() };
        let name = if kind.own_panel() { kind.name().to_string() } else { format!("MasterHub {}", kind.name()) };
        // Those of this kind here, and the panels of this kind in the file that are not: one list
        // for every one of them, so that each has the letter the others leave it.
        let mut same: Vec<&str> = self.surface_modules.iter().filter(|m| m.1 == kind).map(|m| m.0.as_str()).collect();
        if kind.own_panel() {
            let lines = self.surface_config.mappings.iter().map(|m| (m.device.as_str(), m.module.as_str()));
            let carousels = self.surface_config.carousels.iter().map(|c| (c.device.as_str(), c.module.as_str()));
            same.extend(lines.chain(carousels).filter(|(device, _)| Module::own_panel_of(device) == Some(kind)).map(|(_, module)| module));
        }
        same.sort_unstable();
        same.dedup();
        match same.iter().position(|s| *s == serial) {
            Some(i) if same.len() > 1 => format!("{name} {}", module_letter(i)),
            _ => name,
        }
    }

    /// A panel's name in the window: "MasterHub", or a panel of its own as `module_shown` says it.
    fn panel_title(&self, panel: &str) -> String {
        match panel.split_once(':').filter(|(device, _)| Module::own_panel_of(device).is_some()) {
            Some((_, serial)) => self.module_shown(serial),
            None => "MasterHub".to_string(),
        }
    }

    /// The modules of a panel, those here and those named in the file (`surface_panel`): for the
    /// file's functions on a panel's layers, which change the file while they ask.
    fn surface_panel_members(&self, panel: &str) -> std::collections::HashSet<String> {
        self.surface_modules
            .iter()
            .map(|m| m.0.clone())
            .chain(self.surface_config.modules())
            .filter(|m| self.surface_panel(m) == panel)
            .collect()
    }

    /// The lines the window lists for a panel in one block (`None` the base), by their places in the file:
    /// that panel's only, also in a layer, for another panel may have a layer of the same name,
    /// which is its own.
    fn surface_table_rows(&self, panel: &str, block: Option<&str>) -> TableRows {
        let here = |layer: Option<&str>, module: &str| layer == block && self.surface_panel(module) == panel;
        let cfg = &self.surface_config;
        TableRows {
            mappings: cfg.mappings.iter().enumerate().filter(|(_, m)| here(m.layer.as_deref(), &m.module)).map(|(i, _)| i).collect(),
            group_keys: cfg
                .groups
                .iter()
                .enumerate()
                .flat_map(|(i, g)| g.keys.iter().enumerate().map(move |(j, k)| (i, j, k)))
                .filter(|(_, _, k)| here(k.layer.as_deref(), &k.module))
                .map(|(i, j, _)| (i, j))
                .collect(),
            layer_keys: cfg.layer_keys.iter().enumerate().filter(|(_, k)| here(k.within.as_deref(), &k.module)).map(|(i, _)| i).collect(),
        }
    }

    /// The layer that is on for the panel the window shows.
    fn surface_shown_layer(&self) -> Option<String> {
        self.surface_layer_of_panel(&self.surface_shown_panel)
    }

    /// A panel's layer while its keys are still to be chosen (it is not ready).
    fn surface_setup_layer_of(&self, panel: &str) -> Option<String> {
        self.surface_layer_of_panel(panel).filter(|l| !self.surface_config.is_ready(Some(l), &|m| self.surface_panel(m) == panel))
    }

    /// The layer being set up on the panel the window shows.
    fn surface_setup_layer(&self) -> Option<String> {
        self.surface_setup_layer_of(&self.surface_shown_panel)
    }

    /// The screens of the modules here, with their controls: each keypad key, and the dial.
    fn surface_screen_units(&self) -> Vec<(String, String, Vec<String>)> {
        let mut units = Vec::new();
        for (serial, module, _) in &self.surface_modules {
            for (_, screen) in sdr_remote_logic::panel_output::every_screen(*module) {
                let controls = sdr_remote_surface::mapping::controls_of_screen(&screen).into_iter().map(str::to_string).collect();
                units.push((serial.clone(), screen, controls));
            }
        }
        units
    }

    /// The screens to choose in `layer` being set up on `panel` (`SurfaceConfig::to_choose`), of
    /// the modules of that panel that are here.
    fn surface_setup_candidates(&self, layer: &str, panel: &str) -> Vec<(String, String)> {
        let cfg = &self.surface_config;
        self.surface_screen_units()
            .into_iter()
            .filter(|(m, _, _)| self.surface_panel(m) == *panel)
            .filter(|(m, s, controls)| {
                let controls: Vec<&str> = controls.iter().map(String::as_str).collect();
                cfg.to_choose(device_of(&self.surface_modules, m), layer, m, s, &controls)
            })
            .map(|(m, s, _)| (m, s))
            .collect()
    }

    pub(super) fn process_surface_events(&mut self, ctx: &egui::Context) {
        // A question about a change holds for the panel it was asked for: the panel window showing
        // another drops it.
        if self.surface_cut_ask.as_ref().is_some_and(|a| a.panel != self.surface_shown_panel) {
            log::info!("Surface: the question about a change in the panel window dropped, it shows another panel");
            self.surface_cut_ask = None;
        }
        self.surface.set_ctx(ctx);
        let wake = panel_frame::before_events(self);
        // What lives in the panel window goes when it was not drawn last frame (`surface_window_gone`).
        let window = std::mem::take(&mut self.surface_window.shown);
        if !window {
            self.surface_window_gone("the window is not drawn");
        }
        self.surface_group_wizard_still_here();
        // Learning on the dial lives on the panel, not in the panel window: it ends after its time,
        // or when learning in the window or choosing a layer's keys starts.
        if let Some((_, started)) = &self.surface_dial_learn {
            if dial_learn_left(*started, Instant::now()).is_none() {
                log::info!("Surface: learning on the dial ended, nothing learned");
                if let Some((dial, _)) = self.surface_dial_learn.take() {
                    self.surface_dial_note = Some((dial, None, Instant::now()));
                }
            } else if self.surface_window_busy() {
                log::info!("Surface: learning on the dial stopped, learning in the panel window started");
                self.surface_dial_learn = None;
            } else {
                ctx.request_repaint_after(Duration::from_millis(250));
            }
        }
        if let Some(after) = wake {
            ctx.request_repaint_after(after);
        }
        // A note on a key ends by itself: the dial's after learning.
        if self.surface_dial_note.as_ref().is_some_and(|(_, _, t)| t.elapsed() < DIAL_NOTE_FOR) {
            ctx.request_repaint_after(Duration::from_millis(250));
        }

        while let Ok(event) = self.surface.event_rx.try_recv() {
            panel_frame::event(self, event);
        }
        // A layer being set up blinks, also without anything else that redraws.
        if let Some(after) = panel_frame::after_events(self) {
            ctx.request_repaint_after(after);
        }
        if self.surface_levels_wanted() {
            ctx.request_repaint_after(super::audio_levels::LEVEL_EVERY);
        }
        self.surface_update_outputs();
    }

    /// The inverse text being typed, taken out; none when its mapping is gone.
    fn take_inverse_edit(&mut self) -> Option<InverseEdit> {
        InverseEdit::take_standing(&mut self.surface_inverse_edit, &self.surface_config)
    }

    /// The inverse text being typed in the drawing, taken out, as `take_inverse_edit`.
    pub(super) fn take_window_inverse(&mut self) -> Option<InverseEdit> {
        InverseEdit::take_standing(&mut self.surface_window.inverse, &self.surface_config)
    }

    /// Whether the window is learning something, a layer's keys are being chosen, or the carousel
    /// wizard runs (it answers its questions by clicks in the drawing, and writes at Done).
    pub(in crate::ui) fn surface_window_busy(&self) -> bool {
        self.surface_waits_to_learn() || self.surface_setup_layer().is_some() || self.surface_carousel_wizard.is_some() || self.surface_group_wizard.is_some()
    }

    /// Whether the window waits for a press on a panel, to learn it or to choose a screen.
    fn surface_waits_to_learn(&self) -> bool {
        self.surface_learning
            || self.surface_learning_layer_key.is_some()
            || self.surface_learning_back.is_some()
            || self.surface_picking_display.is_some()
    }

    /// Learning a PTT on a dial's press, on the panel itself: three presses of it in a row
    /// start it, and then the next PTT key pressed (in the active layer) becomes the dial's
    /// press there. While it learns, that press does not transmit, a press of the dial stops
    /// it, other presses and turns do nothing, and a release always goes on as usual. Whether
    /// the input was taken.
    fn surface_dial_learn_input(&mut self, serial: &str, control: &str, value: InputValue, counts: bool) -> bool {
        if let Some((dial, _)) = self.surface_dial_learn.clone() {
            let active = self.surface_layer_of(serial);
            let ptt = match value {
                InputValue::Press(true) => match self.surface_config.act(device_of(&self.surface_modules, serial), serial, control, Some(true), active.as_deref(), false, false, &self.surface_groups_on) {
                    Act::Run(f) if f.ptt_target().is_some() => Some(f),
                    _ => None,
                },
                _ => None,
            };
            let f = match dial_learn_step(serial == dial && control == "dialpress", value, ptt) {
                DialLearnStep::Pass => return false,
                DialLearnStep::Ignore => return true,
                DialLearnStep::Stop => {
                    log::info!("Surface: learning on the dial stopped by its press");
                    self.surface_dial_learn = None;
                    self.surface_dial_note = Some((dial, None, Instant::now()));
                    return true;
                }
                DialLearnStep::Learn(f) => f,
            };
            self.surface_dial_learn = None;
            let active = self.surface_layer_of(&dial);
            let before = self.surface_config.clone();
            let changed = self.surface_config.set_in(active.as_deref(), device_of(&self.surface_modules, &dial), &dial, "dialpress", f);
            // The dial asks nothing: what would take a layer its last way in is refused there.
            let stranded = if changed { self.surface_stranded(&self.surface_panel(&dial), &before, &self.surface_config) } else { Vec::new() };
            if !stranded.is_empty() {
                self.surface_config = before;
                log::info!("Surface: {dial} dialpress not learned as {}, it would take {} its last way in", f.config_key(), stranded.join(", "));
            }
            let learned = if changed && stranded.is_empty() {
                self.save_surface_config();
                self.surface_release_ptt("mapping changed");
                log::info!("Surface: {dial} dialpress learned as {} in {}", f.config_key(), active.as_deref().unwrap_or("the base"));
                Some(f)
            } else {
                log::info!("Surface: {dial} dialpress cannot be {} in {}", f.config_key(), active.as_deref().unwrap_or("the base"));
                None
            };
            self.surface_dial_note = Some((dial, learned, Instant::now()));
            return true;
        }
        if self.surface_window_busy() {
            self.surface_dial_clicks.clear();
            return false;
        }
        if control == "dialpress" && value == InputValue::Press(true) && self.module_of(serial) == Some(Module::Dial) {
            // A press on an Ultrabeam frequency being chosen is for that, not one of the three; nor
            // is one while the dial does not show what its press does now (a layer not on it yet).
            let screen = sdr_remote_surface::mapping::screen_of_control(control).unwrap_or(control);
            if !counts || sdr_remote_logic::panel_shown::ub_on_panel(self, serial, screen).is_some() {
                self.surface_dial_clicks.clear();
                return false;
            }
            let active = self.surface_layer_of(serial);
            let slot = self.surface_config.slot(device_of(&self.surface_modules, serial), serial, "dialpress", active.as_deref());
            if !dial_press_learns(slot.as_ref()) {
                self.surface_dial_clicks.clear();
                return false;
            }
            if dial_clicks(&mut self.surface_dial_clicks, Instant::now()) {
                log::info!("Surface: {serial} learning on the dial: press the PTT key for its press");
                self.surface_dial_learn = Some((serial.to_string(), Instant::now()));
                self.surface_dial_note = None;
                self.surface_release_ptt("learning on the dial started");
                // The third press itself does not act.
                return true;
            }
        }
        false
    }

    /// What a dial shows while it learns and just after: `None` otherwise.
    fn dial_learn_content(&self, serial: &str) -> Option<ScreenContent> {
        let plain = |title: String, value: String| ScreenContent { title, value, colour: LAYER_SETUP, bar: None, bar_red_from: None, frame: None, icon: None, icon_off: false, overlay: None, value_first: false, strip: None, meter: None };
        if let Some((dial, started)) = &self.surface_dial_learn {
            if dial == serial {
                let left = dial_learn_left(*started, Instant::now()).unwrap_or(0);
                return Some(plain(rust_i18n::t!("screen_dial_learn").to_string(), format!("{left} s")));
            }
        }
        match &self.surface_dial_note {
            Some((dial, learned, at)) if dial == serial && at.elapsed() < DIAL_NOTE_FOR => Some(match learned {
                Some(f) => plain(rust_i18n::t!("screen_dial_learned").to_string(), self.radio_named(f.label())),
                None => plain(rust_i18n::t!("screen_dial_learn_refused").to_string(), String::new()),
            }),
            _ => None,
        }
    }

    /// Switches the active layer. A panel PTT goes on through it, so the other layers can be looked
    /// at while transmitting: switched on it stays on, held it goes when its key is let go, in
    /// whatever layer (`panel_input::let_go`). Only a layer whose keys are still to be chosen
    /// releases it, for there no key is a PTT. Choices of a layer being set up that was not saved
    /// are dropped.
    pub(super) fn surface_set_layer(&mut self, panel: &str, next: Option<String>, because: &str) {
        panel_frame::set_layer(self, panel, next, because);
    }

    /// The carousel of each module of the panel that can have one (`Module::carousel_knobs`): which
    /// knob, dial or roller it is on (or none), and its layers in their order, each to move or take
    /// out, and the panel's other layers to add. With one, where it shows and what switches it:
    /// its own, or a key chosen in the drawing.
    pub(in crate::ui) fn render_carousel_setup(&mut self, ui: &mut egui::Ui, panel: &str, layers: &[String]) {
        let modules: Vec<(String, Module)> = self.surface_modules_of(panel).into_iter().filter(|m| !m.1.carousel_knobs().is_empty()).map(|m| (m.0, m.1)).collect();
        let named = modules.len() > 1;
        for (serial, module) in modules {
            let now = self.surface_config.carousel_of(&serial).cloned();
            // A knob chosen before its first layer is held here, not in the file.
            let was = now.as_ref().map(|c| c.knob.clone()).or_else(|| self.surface_carousel_knob.get(&serial).cloned());
            let mut knob = was.clone();
            let mut list = now.as_ref().map(|c| c.layers.clone()).unwrap_or_default();
            if let Some(c) = &now {
                let mut with_base = c.with_base;
                if ui
                    .checkbox(&mut with_base, rust_i18n::t!("screen_carousel_with_base").to_string())
                    .on_hover_text(rust_i18n::t!("screen_carousel_with_base_hover").to_string())
                    .changed()
                {
                    self.surface_config.set_carousel_base(&serial, with_base);
                    self.save_surface_config();
                }
            }
            ui.horizontal_wrapped(|ui| {
                let head = rust_i18n::t!("screen_carousel").to_string();
                let head = if named { format!("{head} {}", self.module_shown(&serial)) } else { head };
                ui.label(head).on_hover_text(rust_i18n::t!("screen_carousel_hover").to_string());
                if ui.selectable_label(knob.is_none(), rust_i18n::t!("screen_carousel_none").to_string()).clicked() {
                    knob = None;
                }
                for k in module.carousel_knobs() {
                    if ui.selectable_label(knob.as_deref() == Some(*k), control_shown(k)).clicked() {
                        knob = Some(k.to_string());
                    }
                }
            });
            if let Some(c) = &now {
                self.render_carousel_choices(ui, c);
            }
            if knob.is_some() {
                ui.horizontal_wrapped(|ui| {
                    let mut moved: Option<(usize, usize)> = None;
                    let mut out: Option<usize> = None;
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
                        super::helpers::rule(ui);
                    }
                    if let Some((a, b)) = moved {
                        list.swap(a, b);
                    }
                    if let Some(i) = out {
                        list.remove(i);
                    }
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
            }
            if knob == was && list == now.as_ref().map(|c| c.layers.clone()).unwrap_or_default() {
                continue;
            }
            match &knob {
                Some(k) => {
                    self.surface_carousel_knob.insert(serial.clone(), k.clone());
                }
                None => {
                    self.surface_carousel_knob.remove(&serial);
                }
            }
            self.surface_window_cut(WindowCut::Carousel { serial, knob, list });
        }
    }

    /// Where a carousel shows and what switches it, each its own or a key: named, to choose by a click in
    /// the drawing (`surface_carousel_picked`) or to set back.
    fn render_carousel_choices(&mut self, ui: &mut egui::Ui, c: &sdr_remote_surface::mapping::Carousel) {
        let own_screen = c.display.is_none() && c.shown_on().is_some();
        let own_press = c.switch.is_none() && c.switched_by().is_some();
        let rows = [
            (CarouselPick::Show, "screen_carousel_shown_on", c.display.clone(), own_screen, "screen_carousel_own_screen"),
            (CarouselPick::Switch, "screen_carousel_switched_by", c.switch.clone(), own_press, "screen_carousel_own_press"),
        ];
        for (pick, head, chosen, own, own_text) in rows {
            ui.horizontal_wrapped(|ui| {
                ui.label(rust_i18n::t!(head).to_string());
                let what = match (&chosen, own) {
                    (Some((m, k)), _) => format!("{} {}", self.module_shown(m), control_shown(k)),
                    (None, true) => rust_i18n::t!(own_text).to_string(),
                    (None, false) => rust_i18n::t!("screen_carousel_nothing").to_string(),
                };
                ui.strong(what);
                let picking = self.surface_picking_carousel.as_ref() == Some(&(c.module.clone(), pick));
                if picking {
                    ui.label(look::note(rust_i18n::t!("screen_carousel_pick_hint")));
                    if ui.button(rust_i18n::t!("screen_cancel").to_string()).clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                        self.surface_picking_carousel = None;
                    }
                } else if ui.small_button(rust_i18n::t!("screen_carousel_choose_key").to_string()).clicked() && self.surface_start_waiting("carousel key choice started") {
                    self.surface_picking_carousel = Some((c.module.clone(), pick));
                }
                if chosen.is_some() && ui.small_button(rust_i18n::t!("screen_carousel_back_to_own").to_string()).clicked() {
                    let done = match pick {
                        CarouselPick::Show => self.surface_config.set_carousel_display(&c.module, None),
                        CarouselPick::Switch => self.surface_config.set_carousel_switch(&c.module, None),
                    };
                    if done {
                        log::info!("Surface: carousel of {} {pick:?} back to its own", c.module);
                        self.save_surface_config();
                    }
                }
            });
        }
    }

    /// A key clicked in the drawing while one is chosen for a carousel (`surface_picking_carousel`):
    /// the screen it shows on, or the key that switches it. A key of another panel, one without a
    /// screen to show on, or one the file refuses (`set_carousel_display`, `set_carousel_switch`)
    /// says so and leaves the choice open.
    pub(super) fn surface_carousel_picked(&mut self, serial: &str, control: &str) {
        let Some((carousel, pick)) = self.surface_picking_carousel.clone() else { return };
        let same_panel = self.surface_panel(serial) == self.surface_panel(&carousel);
        let key = (serial.to_string(), control.to_string());
        let done = same_panel
            && match pick {
                CarouselPick::Show => self.surface_config.set_carousel_display(&carousel, Some(key)),
                CarouselPick::Switch => self.surface_config.set_carousel_switch(&carousel, Some(key)),
            };
        if !done {
            self.surface_learn_note = rust_i18n::t!("screen_carousel_pick_refused").to_string();
            return;
        }
        log::info!("Surface: carousel of {carousel} {pick:?} on {serial} {control}");
        self.surface_learn_note.clear();
        self.surface_picking_carousel = None;
        self.save_surface_config();
    }

    /// A change in the panel window that may take a layer its last way there: made at once when it takes
    /// none, else held as a question (`surface_cut_ask`) until it is answered.
    pub(super) fn surface_window_cut(&mut self, cut: WindowCut) {
        let Some(after) = self.surface_cut_applied(&cut) else { return };
        let panel = self.surface_shown_panel.clone();
        let stranded = self.surface_stranded(&panel, &self.surface_config, &after);
        if stranded.is_empty() {
            self.surface_commit_cut(&cut, &panel, after, &[], Vec::new());
        } else {
            let removed = self.surface_removed_too(&panel, &after, &stranded);
            self.surface_cut_ask = Some(CutAsk { cut, panel, before: self.surface_config.clone(), stranded, removed, by_wizard: false });
        }
    }

    /// What a control learned in the panel window changed (from `before` to the file as it is now): kept
    /// when it strands nothing (false), else taken back and held as the same question (true).
    fn surface_hold_learned(&mut self, before: SurfaceConfig, what: String) -> bool {
        let panel = self.surface_shown_panel.clone();
        let after = std::mem::replace(&mut self.surface_config, before);
        let stranded = self.surface_stranded(&panel, &self.surface_config, &after);
        if stranded.is_empty() {
            self.surface_config = after;
            return false;
        }
        log::info!("Surface: {what} would take {} its last way in, asked first", stranded.join(", "));
        let removed = self.surface_removed_too(&panel, &after, &stranded);
        let before = self.surface_config.clone();
        self.surface_cut_ask = Some(CutAsk { cut: WindowCut::Learned { after: Box::new(after), what }, panel, before, stranded, removed, by_wizard: false });
        true
    }

    /// The answer to the open question. It holds only for the question as it was asked: on the panel
    /// it was asked for, about the file as it was then, stranding the same; else nothing happens.
    /// Removing the layers too is refused while a key is being learned, as the layer's own remove
    /// button is.
    pub(super) fn surface_cut_answer(&mut self, answer: CutAnswer) {
        let Some(ask) = self.surface_cut_ask.take() else { return };
        // A start refused under the question said so; answered, that is no longer true.
        if self.surface_learn_note == rust_i18n::t!("screen_drop_busy") {
            self.surface_learn_note.clear();
        }
        if answer == CutAnswer::Cancel {
            return;
        }
        if answer == CutAnswer::RemoveToo && self.surface_waits_for_a_press() {
            self.surface_cut_ask = Some(ask);
            return;
        }
        let after = self.surface_cut_applied(&ask.cut).filter(|after| {
            ask.panel == self.surface_shown_panel && ask.before == self.surface_config && self.surface_stranded(&ask.panel, &self.surface_config, after) == ask.stranded
        });
        let Some(after) = after else {
            log::info!("Surface: an answer to a question that no longer holds, nothing done");
            return;
        };
        // The wizard whose question this was is done now; another question's answer leaves it.
        if ask.by_wizard {
            if let Some(w) = self.surface_carousel_wizard.take() {
                self.surface_carousel_knob.remove(w.module.as_deref().unwrap_or_default());
            }
        }
        if answer == CutAnswer::RemoveToo {
            // What goes is what the question said; the layers it strands on the way go with it.
            let allowed = ask.stranded.iter().chain(&ask.removed).cloned().collect();
            self.surface_commit_cut(&ask.cut, &ask.panel, after, &ask.removed, allowed);
        } else {
            self.surface_commit_cut(&ask.cut, &ask.panel, after, &[], ask.stranded.clone());
        }
    }

    /// What place `n` of an N4 Pro (`serial`) does in `layer`: its turn, its press and its zone,
    /// those that have a function, joined; `None` for none. The one text of a place, for the
    /// wizard's places and the list's row in the drawing.
    pub(super) fn surface_place_text(&self, serial: &str, layer: Option<&str>, n: usize) -> Option<String> {
        let names = self.radio_names();
        let parts: Vec<String> = [format!("knob{n}"), format!("knobpress{n}"), format!("strip{n}")]
            .iter()
            .filter_map(|c| self.surface_config.function_of(sdr_remote_surface::n4pro::DEVICE, serial, c, layer))
            .map(|f| names.label(f.label()))
            .collect();
        (!parts.is_empty()).then(|| parts.join(" / "))
    }

    /// The places of the swipe list of an N4 Pro (`serial`) in `layer` as the drawing's row shows
    /// them: each by its place number (`place_number_shown`), not its spot in the list, which
    /// differ where a knob keeps its place, with what it does or "-".
    pub(super) fn surface_place_chips(&self, serial: &str, layer: Option<&str>) -> Vec<String> {
        let places = self.surface_config.swipe_list(serial, layer).map(|l| l.places).unwrap_or_default();
        places
            .iter()
            .map(|&n| format!("{} {}", place_number_shown(n), self.surface_place_text(serial, layer, n).unwrap_or_else(|| "-".to_string())))
            .collect()
    }

    /// The device a carousel of `serial` is written with: the kind of the module here, else the
    /// device the file has for its carousel; `None` without either (a module gone that had none).
    /// The one rule for the window and the wizard.
    pub(super) fn surface_carousel_device(&self, serial: &str) -> Option<String> {
        self.module_of(serial).map(|m| m.device().to_string()).or_else(|| self.surface_config.carousel_of(serial).map(|c| c.device.clone()))
    }

    /// The panel file as it is after `cut`, or `None` when it changes nothing.
    fn surface_cut_applied(&self, cut: &WindowCut) -> Option<SurfaceConfig> {
        let mut after = self.surface_config.clone();
        let changed = match cut {
            WindowCut::Carousel { serial, knob, list } => {
                let device = self.surface_carousel_device(serial);
                match (knob, list.is_empty(), device) {
                    // A list still empty waits for its first layer.
                    (Some(_), true, _) | (None, _, _) => after.remove_carousel(serial),
                    (Some(k), false, Some(device)) => after.change_carousel(&device, serial, k, list),
                    (Some(_), false, None) => false,
                }
            }
            WindowCut::LayerKey(i) => {
                let before = after.layer_keys.len();
                after.remove_layer_key(*i);
                after.layer_keys.len() != before
            }
            WindowCut::BackKey(layer) => {
                let members = self.surface_panel_members(&self.surface_shown_panel);
                after.remove_back_key(layer, &|m| members.contains(m));
                true
            }
            WindowCut::Learned { after: learned, .. } => {
                after = (**learned).clone();
                true
            }
            // As its button: a key being learned may be going into that layer.
            WindowCut::RemoveLayer(_) if self.surface_waits_for_a_press() => false,
            WindowCut::RemoveLayer(layer) => {
                let members = self.surface_panel_members(&self.surface_shown_panel);
                after.remove_layer(layer, &|m| members.contains(m))
            }
            WindowCut::SetUp(layer) => match self.surface_setup_applied(layer) {
                Some((set_up, ..)) => {
                    after = set_up;
                    true
                }
                None => false,
            },
        };
        changed.then_some(after)
    }

    /// The layers of `panel` that are still there after a change (`before` to `after`) but that the
    /// panel can no longer come into by itself (`SurfaceConfig::reachable`), where it could before.
    fn surface_stranded(&self, panel: &str, before: &SurfaceConfig, after: &SurfaceConfig) -> Vec<String> {
        let of_panel = |m: &str| self.surface_panel(m) == panel;
        after.layers_of(&of_panel).into_iter().filter(|l| before.reachable(l, &of_panel) && !after.reachable(l, &of_panel)).collect()
    }

    /// The layers of `panel` that go when the `stranded` ones are removed too, each with every layer
    /// under it (also one the panel could still come into), and then what that removal strands in
    /// turn (a back key in a layer that went can be the way into the one above it), until nothing
    /// more would.
    fn surface_removed_too(&self, panel: &str, after: &SurfaceConfig, stranded: &[String]) -> Vec<String> {
        let of_panel = |m: &str| self.surface_panel(m) == panel;
        let members = self.surface_panel_members(panel);
        let mut end = after.clone();
        let mut next = stranded.to_vec();
        while !next.is_empty() {
            let before = end.clone();
            for layer in &next {
                end.remove_layer(layer, &|m| members.contains(m));
            }
            next = self.surface_stranded(panel, &before, &end);
        }
        let left = end.layers_of(&of_panel);
        after.layers_of(&of_panel).into_iter().filter(|l| !left.contains(l)).collect()
    }

    /// Makes a change in the panel window: the layers in `remove` go as with their remove button, the file is
    /// saved, a PTT let go, and the panel leaves a layer that went or lost its way out at once, before
    /// an input can go into it. The saves on the way may strand `allowed` of `panel` and nothing
    /// else.
    fn surface_commit_cut(&mut self, cut: &WindowCut, panel: &str, after: SurfaceConfig, remove: &[String], allowed: Vec<String>) {
        self.surface_cut_allowed = Some((panel.to_string(), allowed));
        let set_up = match cut {
            WindowCut::SetUp(layer) => Some((layer.clone(), self.surface_setup_applied(layer))),
            _ => None,
        };
        match cut {
            // Through its own removal: the panel goes up out of it first, a text typed in it goes.
            WindowCut::RemoveLayer(layer) => self.surface_remove(layer),
            _ => self.surface_config = after,
        }
        for layer in remove {
            self.surface_remove(layer);
        }
        self.save_surface_config();
        self.surface_cut_allowed = None;
        self.surface_release_ptt("mapping changed");
        panel_frame::drop_layers_without_key(self);
        match cut {
            WindowCut::BackKey(layer) => log::info!("Surface: layer {layer} goes back with the key that opened it again"),
            WindowCut::Learned { what, .. } => log::info!("Surface: {what}"),
            WindowCut::SetUp(_) => {
                if let Some((layer, Some((_, candidates, kept, empty)))) = set_up {
                    // Only this layer's choices go: another panel's layer being set up keeps its own.
                    self.surface_setup_choice.retain(|unit, _| !candidates.contains(unit));
                    log::info!("Surface: layer {layer} set up: {kept} kept, {empty} empty");
                }
            }
            WindowCut::Carousel { .. } | WindowCut::LayerKey(_) | WindowCut::RemoveLayer(_) => {}
        }
    }

    /// "Choose again" for a layer of the shown panel: its choices and its ready go, which can take a
    /// key it kept from above, so a way into a layer under it, and then it is asked first.
    pub(super) fn surface_redo_layer(&mut self, layer: &str) {
        let members = self.surface_panel_members(&self.surface_shown_panel);
        let before = self.surface_config.clone();
        self.surface_config.reset_layer(layer, &|m| members.contains(m));
        let what = format!("layer {layer}: its keys are chosen again");
        if self.surface_hold_learned(before, what.clone()) {
            return;
        }
        self.save_surface_config();
        self.surface_release_ptt("mapping changed");
        log::info!("Surface: {what}");
    }

    /// The open question of a change in the panel window, with its three answers.
    fn render_cut_ask(&mut self, ui: &mut egui::Ui) {
        let Some(ask) = &self.surface_cut_ask else { return };
        let layers = ask.stranded.join(", ");
        let removed = (ask.removed != ask.stranded).then(|| ask.removed.join(", "));
        let learning = self.surface_waits_for_a_press();
        let mut answer: Option<CutAnswer> = None;
        ui.horizontal_wrapped(|ui| {
            ui.label(look::note(rust_i18n::t!("screen_cut_ask", layers = layers)));
            if let Some(removed) = &removed {
                ui.label(look::note(rust_i18n::t!("screen_cut_removes", layers = removed)));
            }
            if ui.add_enabled(!learning, egui::Button::new(rust_i18n::t!("screen_cut_yes").to_string()).small()).clicked() {
                answer = Some(CutAnswer::RemoveToo);
            }
            if ui.small_button(rust_i18n::t!("screen_cut_no").to_string()).clicked() {
                answer = Some(CutAnswer::OnlyTheChange);
            }
            if ui.small_button(rust_i18n::t!("screen_cancel").to_string()).clicked() {
                answer = Some(CutAnswer::Cancel);
            }
        });
        if let Some(a) = answer {
            self.surface_cut_answer(a);
        }
    }

    /// Saves the keys chosen for the layer being set up, once none is left to choose.
    pub(super) fn surface_save_setup(&mut self) {
        let Some(layer) = self.surface_setup_layer() else { return };
        self.surface_window_cut(WindowCut::SetUp(layer));
    }

    /// The panel file with the choices made for `layer` (the shown panel's layer being set up), and
    /// those choices' units and how many were kept and emptied; `None` while one is still to choose.
    fn surface_setup_applied(&self, layer: &str) -> Option<(SurfaceConfig, Vec<(String, String)>, usize, usize)> {
        if self.surface_setup_layer().as_deref() != Some(layer) {
            return None;
        }
        let panel = self.surface_shown_panel.clone();
        let candidates = self.surface_setup_candidates(layer, &panel);
        if candidates.iter().any(|u| !self.surface_setup_choice.contains_key(u)) {
            return None;
        }
        let mut after = self.surface_config.clone();
        let (mut kept, mut empty) = (0, 0);
        for (module, screen) in &candidates {
            let keep = self.surface_setup_choice[&(module.clone(), screen.clone())];
            after.decide_screen(layer, module, screen, keep);
            if keep { kept += 1 } else { empty += 1 }
        }
        let members = self.surface_panel_members(&panel);
        if !after.set_ready(layer, &|m| members.contains(m)) {
            log::warn!("Surface: layer {layer} set up, but no module of {panel} opens it or has lines in it to mark it so");
        }
        Some((after, candidates, kept, empty))
    }

    /// The first control touched while learning gets the chosen function in the active layer,
    /// if it is a kind of control the function takes (`sdr_remote_surface::fits`) and not a key
    /// on the way to that layer.
    fn surface_learn(&mut self, serial: &str, control: &str, value: InputValue) {
        // A release is never the control being learned: it belongs to the press before,
        // which may have been a PTT key held while "Learn" was clicked.
        if value == InputValue::Press(false) {
            return;
        }
        self.surface_put(serial, control, value.kind(), self.surface_learn_action, self.surface_learn_new_place, "learned");
    }

    /// Whether a function can be dragged onto a control in the drawing of the panels: not while
    /// the window learns or chooses the keys of a new layer, nor while a question waits for its answer.
    pub(super) fn surface_can_drop(&self) -> bool {
        !self.surface_modules.is_empty() && !self.surface_window_busy() && self.surface_cut_ask.is_none()
    }

    /// A function dragged onto `control` of module `serial` in the drawing of the panels: put
    /// there as learning puts it (`surface_put`), with the same refusals, file and PTT. Only on a
    /// module that is here and a control it has; true when it was taken.
    pub(super) fn surface_drop(&mut self, serial: &str, control: &str, f: RadioFunction) -> bool {
        let module = self.surface_modules.iter().find(|m| m.0 == serial).map(|m| m.1);
        let Some(kind) = module.and_then(|m| sdr_remote_logic::panel_layout::places(m).into_iter().find(|p| p.control == control)).map(|p| p.kind) else {
            return false;
        };
        if !self.surface_can_drop() {
            self.surface_learn_note = rust_i18n::t!("screen_drop_busy").to_string();
            return false;
        }
        let place = self.surface_place_of(serial, control);
        self.surface_put(serial, &place, kind, f, false, "dropped")
    }

    /// The carousel of `serial` with its stop at `from` put at `to`, dragged in the drawing: the
    /// same change as the section's arrows (`WindowCut::Carousel`), asked first when it would take a
    /// layer its last way in.
    pub(super) fn surface_carousel_move(&mut self, serial: &str, from: usize, to: usize) {
        let Some(c) = self.surface_config.carousel_of(serial).cloned() else { return };
        let Some(list) = window::moved_to(&c.layers, from, to).filter(|l| *l != c.layers) else { return };
        log::info!("Surface: {serial} carousel stop {} moved from place {} to {}", c.layers[from], from + 1, to + 1);
        self.surface_window_cut(WindowCut::Carousel { serial: serial.to_string(), knob: Some(c.knob), list });
    }

    /// The place at `from` of the swipe list of N4 Pro `serial` in its panel's layer put at `to`,
    /// dragged in the drawing, with all it has (`SurfaceConfig::move_place`); saved, and a PTT let
    /// go as for any change of what a control does.
    pub(super) fn surface_move_place(&mut self, serial: &str, from: usize, to: usize) {
        let layer = self.surface_layer_of(serial);
        // The numbers the row shows: `from` and `to` are spots in the list, not places.
        let places = self.surface_config.swipe_list(serial, layer.as_deref()).map(|l| l.places).unwrap_or_default();
        let shown = |i: usize| places.get(i).map(|&n| place_number_shown(n)).unwrap_or_default();
        if !self.surface_config.move_place(serial, layer.as_deref(), from, to) {
            if self.surface_config.place_move_keys_on_a_member(serial, layer.as_deref(), from, to) {
                self.surface_learn_note = rust_i18n::t!("screen_place_onto_member_screen").to_string();
            }
            return;
        }
        log::info!("Surface: {serial} place {} of the list in {} moved to where place {} was", shown(from), layer.as_deref().unwrap_or("the base"), shown(to));
        self.save_surface_config();
        self.surface_picking_display = None;
        self.surface_drop_inverse_edits(serial);
        self.surface_release_ptt("mapping changed");
    }

    /// The two texts of an inverse that can be being typed: in the list of the window and in the
    /// drawing. Whatever follows a mapping (a layer renamed or removed, a place moved) follows both.
    fn surface_inverse_edits(&mut self) -> [&mut Option<InverseEdit>; 2] {
        [&mut self.surface_inverse_edit, &mut self.surface_window.inverse]
    }

    /// The texts of an inverse being typed for a control of `serial` dropped: its places were
    /// numbered again, so the place a text was for may now hold another function.
    fn surface_drop_inverse_edits(&mut self, serial: &str) {
        for edit in self.surface_inverse_edits() {
            if edit.as_ref().is_some_and(|e| e.module == serial) {
                *edit = None;
            }
        }
    }

    /// Whether `physical` of `serial` is a place of a swipe list in its panel's layer, where a key
    /// into a layer, out of it or of a group is not learned (it would move with a swipe): then said
    /// so, for the panel and the drawing alike.
    pub(super) fn surface_refuse_a_key_on_the_list(&mut self, serial: &str, physical: &str) -> bool {
        let layer = self.surface_layer_of(serial);
        let refused = self.surface_config.is_list_place(serial, physical, layer.as_deref());
        if refused {
            self.surface_learn_note = rust_i18n::t!("screen_place_functions_only").to_string();
        }
        refused
    }

    /// The place at `at` of the swipe list of N4 Pro `serial` in its panel's layer, dragged out of
    /// its row in the drawing, taken away with all it has (`SurfaceConfig::remove_place`); saved,
    /// and a PTT let go as for any change of what a control does.
    pub(super) fn surface_remove_place(&mut self, serial: &str, at: usize) {
        let layer = self.surface_layer_of(serial);
        if !self.surface_config.remove_place(serial, layer.as_deref(), at) {
            let last = self.surface_config.swipe_list(serial, layer.as_deref()).map_or(0, |l| l.places.len().saturating_sub(1));
            if self.surface_config.place_move_keys_on_a_member(serial, layer.as_deref(), at, last) {
                self.surface_learn_note = rust_i18n::t!("screen_place_onto_member_screen").to_string();
            }
            return;
        }
        log::info!("Surface: {serial} place {} of the list in {} taken away", at + 1, layer.as_deref().unwrap_or("the base"));
        self.save_surface_config();
        self.surface_picking_display = None;
        self.surface_drop_inverse_edits(serial);
        self.surface_release_ptt("mapping changed");
    }

    /// The stop at `at` of the carousel of `serial`, dragged out of its row in the drawing: out of
    /// the carousel, as the section's remove button takes it (`WindowCut::Carousel`, asked first when
    /// it takes a layer its last way in; the last stop takes the carousel away).
    pub(super) fn surface_carousel_drop(&mut self, serial: &str, at: usize) {
        let Some(c) = self.surface_config.carousel_of(serial).cloned() else { return };
        if at >= c.layers.len() {
            return;
        }
        let mut list = c.layers.clone();
        let stop = list.remove(at);
        log::info!("Surface: {serial} carousel stop {stop} dragged out");
        self.surface_window_cut(WindowCut::Carousel { serial: serial.to_string(), knob: Some(c.knob), list });
    }

    /// `f`, dropped on the "+" of the list of N4 Pro `serial` in the drawing, on a new place of the
    /// list: as "learn as a new place" puts it (`surface_put` with a new place), on the part of a
    /// knob that takes it (`new_place_part`): its turn for a function that turns, else its zone,
    /// where a press shows its state. A function no part takes is refused.
    pub(super) fn surface_add_place(&mut self, serial: &str, f: RadioFunction) -> bool {
        if !self.surface_can_drop() {
            self.surface_learn_note = rust_i18n::t!("screen_drop_busy").to_string();
            return false;
        }
        let Some(part) = sdr_remote_surface::mapping::new_place_part(f, false) else { return false };
        let Some(kind) = sdr_remote_logic::panel_layout::places(Module::N4Pro).into_iter().find(|p| p.control == part).map(|p| p.kind) else { return false };
        self.surface_put(serial, part, kind, f, true, "dropped on a new place")
    }

    /// Takes mapping `i` away: the one way a function leaves a control, by the list's remove button
    /// and by dragging it off in the drawing. The file is saved and a PTT let go, as for any change
    /// of what a control does.
    pub(super) fn surface_remove_mapping(&mut self, i: usize) {
        let Some(m) = self.surface_config.mappings.get(i) else { return };
        log::info!("Surface: {} {} {} taken off in {}", m.module, m.control, m.function.config_key(), m.layer.as_deref().unwrap_or("the base"));
        self.surface_config.remove(i);
        self.save_surface_config();
        self.surface_picking_display = None;
        self.surface_release_ptt("mapping changed");
    }

    /// The function of `control` of module `serial` in its panel's layer, dragged off it in the
    /// drawing: taken away when it is the control's own there (`surface_own_mapping`), at the place
    /// it is at. Not while a drop could not go either. True when it was taken away.
    pub(super) fn surface_take_off(&mut self, serial: &str, control: &str) -> bool {
        if !self.surface_can_drop() {
            self.surface_learn_note = rust_i18n::t!("screen_drop_busy").to_string();
            return false;
        }
        let Some(i) = self.surface_own_mapping(serial, control) else { return false };
        self.surface_remove_mapping(i);
        true
    }

    /// The mapping a control of module `serial` has of its own in its panel's layer, at the place it
    /// is at: what can be dragged off it. None for what it takes from a layer above.
    pub(super) fn surface_own_mapping(&self, serial: &str, control: &str) -> Option<usize> {
        let place = self.surface_place_of(serial, control);
        let layer = self.surface_layer_of(serial);
        self.surface_config.mappings.iter().position(|m| m.module == serial && m.control == place && m.layer == layer)
    }

    /// What a control of module `serial` is in its panel's layer, as an input of it goes
    /// (`panel_frame`): an N4 Pro's knob the place of the swipe list it is at, the press at the
    /// carousel knob's place the carousel's press; any other control itself. The drawing shows and
    /// takes a drop there.
    pub(super) fn surface_place_of(&self, serial: &str, control: &str) -> String {
        let layer = self.surface_layer_of(serial);
        sdr_remote_logic::panel_input::at_place(self, serial, control, layer.as_deref())
            .or_else(|| self.surface_config.carousel_of(serial).and_then(|c| sdr_remote_surface::mapping::press_of_turn(&c.knob)))
            .unwrap_or_else(|| control.to_string())
    }

    /// Puts `f` on `control` (a control of kind `kind`) of module `serial`, in the layer its panel
    /// is in: the one way a function goes on a control from the window, by learning and by dragging.
    /// Refused, with the reason in the note, when the control is not of a kind the function takes,
    /// on another panel than the shown one, or on the way to the layer; `new_place` puts it on a new
    /// place of an N4 Pro's swipe list instead. True when it was taken, also when the file then
    /// waits on the question it asks (`surface_hold_learned`).
    fn surface_put(&mut self, serial: &str, control: &str, kind: ControlKind, f: RadioFunction, new_place: bool, how: &str) -> bool {
        if !f.accepts(kind) {
            self.surface_learn_note = rust_i18n::t!("screen_surface_wrong_kind").to_string();
            return false;
        }
        // Learning goes into the layer the window shows: a control of another panel is refused.
        if self.surface_panel(serial) != self.surface_shown_panel {
            self.surface_learn_note = rust_i18n::t!("screen_other_panel").to_string();
            return false;
        }
        let layer = self.surface_layer_of(serial);
        let before = self.surface_config.clone();
        // A new place of the swipe list: the same part of the place after the last, its strip zone
        // above it showing what its knob turns.
        let place = if new_place {
            let n4 = self.surface_modules.iter().any(|m| m.0 == serial && m.1 == sdr_remote_surface::masterhub::Module::N4Pro);
            match n4.then(|| self.surface_config.new_place(serial, control, layer.as_deref())).flatten() {
                Some(place) => Some(place),
                None => {
                    self.surface_learn_note = if n4 && !self.surface_config.has_a_free_knob(serial, layer.as_deref()) {
                        rust_i18n::t!("screen_place_no_free_knob").to_string()
                    } else {
                        rust_i18n::t!("screen_place_needs_a_knob").to_string()
                    };
                    return false;
                }
            }
        } else {
            None
        };
        let control = place.as_deref().unwrap_or(control);
        if !self.surface_config.set_in(layer.as_deref(), device_of(&self.surface_modules, serial), serial, control, f) {
            self.surface_learn_note = if self.surface_config.is_carousel_press(serial, control) {
                rust_i18n::t!("screen_carousel_press").to_string()
            } else if self.surface_config.is_taken_by_a_carousel(serial, control) {
                rust_i18n::t!("screen_carousel_screen").to_string()
            } else if f.meter().is_some() && !sdr_remote_surface::mapping::carries_a_meter(control) {
                rust_i18n::t!("screen_meter_needs_a_screen").to_string()
            } else if f.transmits().is_some() && self.surface_config.is_member_screen(serial, control) {
                rust_i18n::t!("screen_ptt_on_member_screen").to_string()
            } else if f.ptt_target().is_some() && sdr_remote_surface::n4pro::has_no_release(device_of(&self.surface_modules, serial), control) {
                rust_i18n::t!("screen_ptt_on_a_press_without_release").to_string()
            } else {
                rust_i18n::t!("screen_layer_on_the_way").to_string()
            };
            return false;
        }
        if place.is_some() {
            self.surface_config.show_on_its_strip(layer.as_deref(), serial, control);
        }
        self.surface_learning = false;
        self.surface_learn_new_place = false;
        self.surface_learn_note.clear();
        let what = format!("{serial} {control} {how} as {} in {}", f.config_key(), layer.as_deref().unwrap_or("the base"));
        if self.surface_hold_learned(before, what.clone()) {
            return true;
        }
        self.save_surface_config();
        self.surface_release_ptt("mapping changed");
        log::info!("Surface: {what}");
        true
    }

    /// The first press while learning a layer key makes that control, in the layer above the
    /// new one (the active one), the key that opens it. Only a press: a layer is opened with a
    /// key or a knob press. A turn of the knob of the module's carousel (or of the knob chosen
    /// for one that has no layer yet) puts the new layer last in that carousel instead, with no
    /// key, and the panel goes to it to be set up.
    fn surface_learn_layer_key(&mut self, serial: &str, control: &str, value: InputValue) {
        if value == InputValue::Press(false) {
            return;
        }
        let carousel_knob = self.surface_config.carousel_of(serial).map(|c| c.knob.clone()).or_else(|| self.surface_carousel_knob.get(serial).cloned());
        // The press of a carousel's knob, or of the knob chosen for one that has no layer yet, is
        // its press already: no key of any kind. A key chosen to switch one is refused by
        // `set_layer_key`, and `surface_key_refused` says so.
        if carousel_knob.as_deref().and_then(sdr_remote_surface::mapping::press_of_turn).as_deref() == Some(control) {
            self.surface_learn_note = rust_i18n::t!("screen_carousel_press").to_string();
            return;
        }
        let target = match self.surface_learning_layer_key.clone() {
            Some(LearningKey::Layer(target)) => target,
            Some(LearningKey::Swap(first, second)) if value == InputValue::Press(true) => return self.surface_learn_swap_key(serial, control, &first, &second),
            Some(LearningKey::Swap(..)) => {
                self.surface_learn_note = rust_i18n::t!("screen_layer_key_hint").to_string();
                return;
            }
            None => return,
        };
        let into_carousel = matches!(value, InputValue::Relative(_)) && carousel_knob.as_deref() == Some(control);
        if value != InputValue::Press(true) && !into_carousel {
            self.surface_learn_note = rust_i18n::t!("screen_layer_key_hint").to_string();
            return;
        }
        // A layer is the panel's the window shows (the new one comes under the layer on there): its key
        // is on that panel. Another panel may have a layer of the same name; it is another layer.
        let panel = self.surface_shown_panel.clone();
        if self.surface_panel(serial) != panel {
            self.surface_learn_note = rust_i18n::t!("screen_other_panel").to_string();
            return;
        }
        let before = self.surface_config.clone();
        if into_carousel {
            let device = device_of(&self.surface_modules, serial).to_string();
            if !self.surface_config.add_to_carousel(&device, serial, control, &target) {
                self.surface_learn_note = rust_i18n::t!("screen_carousel_add_refused").to_string();
                return;
            }
        } else if !self.surface_config.set_layer_key(parent(&target), serial, control, &target) {
            self.surface_learn_note = self.surface_key_refused(serial, control);
            return;
        }
        self.surface_learning_layer_key = None;
        self.surface_learning_back = None;
        self.surface_learn_note.clear();
        // The first stop makes the carousel, which takes what its knob's press did: asked first too.
        let what = if into_carousel { format!("layer {target} put last in the carousel of {serial}") } else { format!("{serial} {control} learned as the key of layer {target}") };
        if self.surface_hold_learned(before, what) {
            return;
        }
        if into_carousel {
            self.surface_carousel_knob.remove(serial);
            self.surface_adding_turn = Some(AddingTurn {
                serial: serial.to_string(),
                control: control.to_string(),
                at: Instant::now(),
                taken: 0,
                longest_gap: Duration::ZERO,
            });
        }
        self.save_surface_config();
        self.surface_release_ptt("mapping changed");
        if into_carousel {
            log::info!("Surface: layer {target} put last in the carousel of {serial}");
            // As a turn of the carousel would: the panel goes to the new layer, to set it up.
            self.surface_set_layer(&panel, Some(target), "a new layer in the carousel");
        } else {
            log::info!("Surface: {serial} {control} learned as the key of layer {target}");
        }
    }

    /// The way out of a layer is the key of its first layer under the base: with none left on a
    /// module that is here (removed, learned over, its module gone), back home.
    pub(super) fn surface_drop_layers_without_key(&mut self) {
        panel_frame::drop_layers_without_key(self);
    }

    pub(super) fn surface_start_pages(&mut self) {
        panel_frame::start_pages(self);
    }

    /// Renames `layer` to the name typed in the window; every line that names it follows, and so
    /// does the layer that is on on any panel.
    pub(super) fn surface_rename(&mut self, layer: &str) {
        let name = self.surface_rename_layer.trim().to_string();
        let panel = self.surface_shown_panel.clone();
        let members = self.surface_panel_members(&panel);
        let Some(new) = self.surface_config.rename_layer(layer, &name, &|m| members.contains(m)) else {
            self.surface_learn_note = rust_i18n::t!("screen_layer_rename_bad").to_string();
            return;
        };
        // Only this panel's layer was renamed: another panel in a layer of the old name stays in it.
        if let Some(on) = self.surface_layers.get_mut(&panel) {
            if let Some(moved) = sdr_remote_surface::mapping::renamed(on, layer, &new) {
                *on = moved;
            }
        }
        // A text being typed goes along with its mapping, in the list and in the drawing.
        let members = self.surface_panel_members(&panel);
        for edit in self.surface_inverse_edits() {
            if let Some(on) = edit.as_mut().filter(|e| members.contains(&e.module)).and_then(|e| e.layer.as_mut()) {
                if let Some(moved) = sdr_remote_surface::mapping::renamed(on, layer, &new) {
                    *on = moved;
                }
            }
        }
        self.save_surface_config();
        self.surface_release_ptt("mapping changed");
        log::info!("Surface: layer {layer} renamed to {new}");
        self.surface_rename_layer.clear();
        self.surface_learn_note.clear();
    }

    /// Removes a layer with everything under it. A panel that is in it goes to the layer above
    /// that it has (`above_on`) first, as with its key, so a PTT held there is released and
    /// unsaved choices go.
    pub(super) fn surface_remove(&mut self, layer: &str) {
        // As its button: a key being learned may be going into that layer.
        if self.surface_waits_for_a_press() {
            return;
        }
        let inside = |l: &str| sdr_remote_surface::mapping::renamed(l, layer, layer).is_some();
        // The layer is the shown panel's; another panel in a layer of the same name stays in it.
        let panel = self.surface_shown_panel.clone();
        if self.surface_layers.get(&panel).is_some_and(|on| inside(on)) {
            let above = self.surface_config.above_on(layer, &|m| self.surface_panel(m) == panel).map(str::to_string);
            self.surface_set_layer(&panel, above, ", the one below is removed");
        }
        let members = self.surface_panel_members(&panel);
        for edit in self.surface_inverse_edits() {
            if edit.as_ref().is_some_and(|e| e.layer.as_deref().is_some_and(inside) && members.contains(&e.module)) {
                *edit = None;
            }
        }
        if self.surface_config.remove_layer(layer, &|m| members.contains(m)) {
            self.save_surface_config();
            self.surface_release_ptt("mapping changed");
            log::info!("Surface: layer {layer} removed, with what is under it");
        }
        self.surface_learn_note.clear();
    }

    /// The first press while learning a swap key makes that control, on the panel the window shows,
    /// the swap key between two pages of the base; refused as a layer key is when either page is
    /// another panel's.
    fn surface_learn_swap_key(&mut self, serial: &str, control: &str, first: &str, second: &str) {
        let panel = self.surface_shown_panel.clone();
        if self.surface_panel(serial) != panel {
            self.surface_learn_note = rust_i18n::t!("screen_other_panel").to_string();
            return;
        }
        let before = self.surface_config.clone();
        if !self.surface_config.set_swap_key(serial, control, first, second) {
            self.surface_learn_note = self.surface_key_refused(serial, control);
            return;
        }
        self.surface_learning_layer_key = None;
        self.surface_learning_back = None;
        self.surface_learn_note.clear();
        let what = format!("{serial} {control} learned as the swap key of {first} and {second}");
        if self.surface_hold_learned(before, what.clone()) {
            return;
        }
        self.save_surface_config();
        self.surface_release_ptt("mapping changed");
        log::info!("Surface: {what}");
    }

    /// The first press while learning a back key makes that control the way back out of its layer.
    fn surface_learn_back_key(&mut self, serial: &str, control: &str, value: InputValue) {
        if value == InputValue::Press(false) {
            return;
        }
        if value != InputValue::Press(true) {
            self.surface_learn_note = rust_i18n::t!("screen_back_key_hint").to_string();
            return;
        }
        let Some(layer) = self.surface_learning_back.clone() else { return };
        if self.surface_panel(serial) != self.surface_shown_panel {
            self.surface_learn_note = rust_i18n::t!("screen_other_panel").to_string();
            return;
        }
        let before = self.surface_config.clone();
        if !self.surface_config.set_back_key(&layer, serial, control) {
            self.surface_learn_note = self.surface_key_refused(serial, control);
            return;
        }
        self.surface_learning_back = None;
        self.surface_learn_note.clear();
        let what = format!("{serial} {control} learned as the way back of layer {layer}");
        if self.surface_hold_learned(before, what.clone()) {
            return;
        }
        self.save_surface_config();
        self.surface_release_ptt("mapping changed");
        log::info!("Surface: {what}");
    }

    /// Why a group key or layer key was refused on a control: a carousel's switch or screen, the
    /// screen of a member, else a key on the way (names are checked before learning starts).
    fn surface_key_refused(&self, serial: &str, control: &str) -> String {
        let key = if self.surface_config.is_carousel_press(serial, control) {
            "screen_carousel_press"
        } else if self.surface_config.is_carousel_screen(serial, control) {
            "screen_carousel_screen"
        } else if self.surface_config.is_member_screen(serial, control) {
            "screen_key_on_member_screen"
        } else {
            "screen_layer_on_the_way"
        };
        rust_i18n::t!(key).to_string()
    }

    /// Starts choosing the screen mapping `i` shows on ("Show on"): the one way it starts, from the
    /// list's button and from the drawing. Whatever else was being learned stops, and a PTT is let
    /// go.
    pub(super) fn surface_start_picking_display(&mut self, i: usize) {
        let Some(m) = self.surface_config.mappings.get(i) else { return };
        let wanted = (m.layer.clone(), m.module.clone(), m.control.clone());
        if self.surface_start_waiting("screen choice started") {
            self.surface_picking_display = Some(wanted);
        }
    }

    /// Before anything starts waiting for a press on a panel (learning a function, a layer key, a swap
    /// key or a way back, choosing a screen or a carousel's key): whatever else waited stops, its note
    /// goes and a PTT is let go, so two never wait at once. Not while a question about a change is open:
    /// a learning then would change the file under the question's answer, and the note says why. Whether
    /// it may start. Learning on the dial runs beside this, on the panel, with its own refusals.
    #[must_use = "only a yes may make something wait"]
    pub(super) fn surface_start_waiting(&mut self, why: &str) -> bool {
        if self.surface_cut_ask.is_some() {
            self.surface_learn_note = rust_i18n::t!("screen_drop_busy").to_string();
            return false;
        }
        self.surface_stop_waiting(why);
        true
    }

    /// Whether anything waits for a press on a panel: what `surface_waits_to_learn` names, or a
    /// carousel's key being chosen.
    pub(super) fn surface_waits_for_a_press(&self) -> bool {
        self.surface_waits_to_learn() || self.surface_picking_carousel.is_some()
    }

    /// What lives in the drawing only, when the window is not drawn (closed, or not drawn a frame):
    /// the carousel wizard, the group wizard and the questions whether a group or a layer may be removed stop with
    /// nothing changed; whatever waits for a press stops (a forgotten learn would turn the next key
    /// pressed into something else unseen); and a question about a change is dropped, as nobody can
    /// answer it and what it holds back would stay undone unseen. The one list, for both ways out.
    pub(super) fn surface_window_gone(&mut self, why: &str) {
        self.surface_carousel_wizard_cancel(why);
        self.surface_group_wizard_cancel(why);
        self.surface_group_removing = None;
        self.surface_remove_ask = None;
        if self.surface_waits_for_a_press() {
            self.surface_stop_waiting(&format!("{why}, learning stopped"));
        }
        if self.surface_cut_ask.take().is_some() {
            log::info!("Surface: the question about a change dropped, {why}");
        }
    }

    /// Whatever waits for a press on a panel stops (`surface_start_waiting`), its note goes and a PTT is
    /// let go.
    pub(super) fn surface_stop_waiting(&mut self, why: &str) {
        self.surface_learning = false;
        self.surface_learn_new_place = false;
        self.surface_learning_layer_key = None;
        self.surface_learning_back = None;
        self.surface_picking_display = None;
        self.surface_picking_carousel = None;
        self.surface_learn_note.clear();
        self.surface_release_ptt(why);
    }

    /// Puts the text typed for a mapping's inverse on it, none when empty: the one way, from the
    /// list and from the drawing. Saved when it was taken.
    pub(super) fn surface_set_inverse(&mut self, edit: InverseEdit) {
        // The other place typing for the same mapping lets its text go: else the list writes its
        // older text over this one as soon as it loses focus.
        for other in self.surface_inverse_edits() {
            if other.as_ref().is_some_and(|o| o.same_mapping(&edit)) {
                *other = None;
            }
        }
        let InverseEdit { layer, module, control, text, .. } = edit;
        let text = Some(text).filter(|t| !t.is_empty());
        if self.surface_config.set_inverse(layer.as_deref(), &module, &control, text.as_deref()) {
            log::info!("Surface: {module} {control} inverse {}", text.as_deref().unwrap_or("off"));
            self.save_surface_config();
        }
    }

    /// Stops choosing a screen, nothing chosen.
    pub(super) fn surface_cancel_picking_display(&mut self) {
        self.surface_picking_display = None;
        self.surface_learn_note.clear();
    }

    /// While choosing a screen for a mapping: the first key or dial touched is the screen.
    fn surface_pick_display(&mut self, serial: &str, control: &str, value: InputValue) {
        if value == InputValue::Press(false) {
            return;
        }
        let screen = self.module_of(serial).and_then(|m| screen_of(m, control));
        let (Some((layer, module, shown)), Some(screen)) = (self.surface_picking_display.clone(), screen) else {
            self.surface_learn_note = rust_i18n::t!("screen_pick_screen_hint").to_string();
            return;
        };
        // "Toon op" stays on one panel.
        if self.surface_panel(&module) != self.surface_panel(serial) {
            self.surface_learn_note = rust_i18n::t!("screen_other_panel").to_string();
            return;
        }
        if !self.surface_config.set_display(layer.as_deref(), &module, &shown, serial, &screen) {
            self.surface_picking_display = None;
            return;
        }
        self.save_surface_config();
        log::info!("Surface: {module} {shown} shows on {serial} {screen} in {}", layer.as_deref().unwrap_or("the base"));
        self.surface_picking_display = None;
        self.surface_learn_note.clear();
    }

    /// A surface key on a PTT function: hold-to-talk, or press on / press off.
    fn surface_ptt(&mut self, target: u8, down: bool, available: bool) {
        let toggle = self.surface_config.ptt_toggle;
        let (latches, resampled) = self.tx_latches(target);
        *latches = surface_ptt_latches(*latches, toggle, available, down, resampled);
    }

    /// Which transmitters a panel keys now: the SDR, radio 1, radio 2.
    fn surface_ptt_on(&mut self) -> [bool; 3] {
        [0u8, 1, 2].map(|t| self.tx_latches(t).0.surface)
    }


    /// Releases every surface PTT, on every transmitter. Also whenever a mapping or the PTT
    /// mode changes, or learning or choosing a screen starts: the release of a key held
    /// through that change would otherwise find a different meaning (learning, no function,
    /// toggle) and leave the transmitter on.
    pub(super) fn surface_release_ptt(&mut self, why: &str) {
        // An Ultrabeam frequency being chosen goes too: the screen or the key that would confirm
        // it may now be another.
        self.ub_chosen = None;
        self.surface_memory.ptt.clear();
        let held = self.surface_ptt_on();
        log::info!("Surface: {why}, its PTT released (thetis={} yaesu1={} yaesu2={})", held[0], held[1], held[2]);
        for target in 0u8..3 {
            let (latches, resampled) = self.tx_latches(target);
            *latches = latches.hold(PttSource::Surface, false, resampled);
        }
    }

    /// Puts on every module what it should show now (`panel_output`).
    pub(crate) fn surface_update_outputs(&mut self) {
        self.surface_icons.refresh();
        self.surface_levels_take();
        panel_output::update(self);
    }

    /// The two antennas of the RF2K-S toggle key; only while that function is chosen or mapped, on
    /// a panel or on MIDI.
    fn render_rf2k_antennas(&mut self, ui: &mut egui::Ui) {
        let f = RadioFunction::Rf2kAntToggle;
        let cfg = &self.surface_config;
        let used = self.surface_learn_action == f
            || self.midi_learn_action == f
            || cfg.mappings.iter().any(|m| m.function == f)
            || self.midi.get_mappings().iter().any(|m| m.action == f);
        if !used {
            return;
        }
        let was = cfg.rf2k_antennas;
        let (mut first, mut second) = was;
        ui.horizontal(|ui| {
            ui.label(rust_i18n::t!("screen_rf2k_antennas").to_string());
            for (id, pick, other) in [("rf2k_antenna_a", &mut first, was.1), ("rf2k_antenna_b", &mut second, was.0)] {
                egui::ComboBox::from_id_salt(id).selected_text(super::radio_state::rf2k_antenna_name(*pick)).width(70.0).show_ui(ui, |ui| {
                    for antenna in (1..=5).filter(|a| *a != other) {
                        ui.selectable_value(pick, antenna, super::radio_state::rf2k_antenna_name(antenna));
                    }
                });
            }
        });
        if (first, second) != was {
            self.surface_config.rf2k_antennas = (first, second);
            self.save_surface_config();
        }
    }

    /// The name of a new layer under the one that is on, and its "+": its key is learned at once,
    /// by a press on the panel or a click in the drawing (`surface_learn_layer_key`). The drawing of
    /// the panels shows it.
    pub(super) fn render_new_layer(&mut self, ui: &mut egui::Ui, tab_layer: &Option<String>) {
        // Not under the wizard either, whose questions the drawing answers.
        if self.surface_setup_layer().is_none() && self.surface_learning_layer_key.is_none() && self.surface_carousel_wizard.is_none() {
            ui.add(egui::TextEdit::singleline(&mut self.surface_new_layer).desired_width(80.0).hint_text(rust_i18n::t!("screen_layer_new").to_string()));
            if ui.add_enabled(!self.surface_modules.is_empty(), egui::Button::new("+").small()).clicked() {
                let name = self.surface_new_layer.trim().to_string();
                if SurfaceConfig::layer_name_fits(&name) {
                    let target = match &tab_layer {
                        Some(a) => format!("{a}/{name}"),
                        None => name,
                    };
                    if self.surface_start_waiting("learning started") {
                        self.surface_learning_layer_key = Some(LearningKey::Layer(target));
                        self.surface_new_layer.clear();
                    }
                } else {
                    self.surface_learn_note = rust_i18n::t!("screen_layer_name_bad").to_string();
                }
            }
        }
    }

    /// Choosing the keys of a layer being set up, and for the layer that is on: choose again,
    /// rename and remove (asked once more). The drawing of the panels shows it.
    pub(super) fn render_layer_setup(&mut self, ui: &mut egui::Ui, shown_panel: &str, tab_layer: &Option<String>) {
        // Choosing the keys of a new layer: what is left, all at once, and save.
        if let Some(layer) = self.surface_setup_layer() {
            let candidates = self.surface_setup_candidates(&layer, &shown_panel);
            let left = candidates.iter().filter(|u| !self.surface_setup_choice.contains_key(*u)).count();
            ui.label(look::note(rust_i18n::t!("screen_layer_setup", layer = layer, n = left)));
            ui.horizontal(|ui| {
                if ui.button(rust_i18n::t!("screen_layer_keep_all").to_string()).clicked() {
                    for u in &candidates {
                        self.surface_setup_choice.insert(u.clone(), true);
                    }
                }
                if ui.button(rust_i18n::t!("screen_layer_empty_all").to_string()).clicked() {
                    for u in &candidates {
                        self.surface_setup_choice.insert(u.clone(), false);
                    }
                }
                if ui.add_enabled(left == 0, egui::Button::new(rust_i18n::t!("screen_layer_save").to_string())).clicked() {
                    self.surface_save_setup();
                }
            });
        } else if let Some(layer) = tab_layer.clone() {
            let mut rename = false;
            ui.horizontal(|ui| {
                if ui.small_button(rust_i18n::t!("screen_layer_redo").to_string()).clicked() {
                    self.surface_redo_layer(&layer);
                }
                ui.add(egui::TextEdit::singleline(&mut self.surface_rename_layer).desired_width(80.0).hint_text(rust_i18n::t!("screen_layer_new_name").to_string()));
                rename = ui
                    .add_enabled(!self.surface_window_busy(), egui::Button::new(rust_i18n::t!("screen_layer_rename").to_string()).small())
                    .on_hover_text(rust_i18n::t!("screen_layer_rename_hover").to_string())
                    .clicked();
            });
            if rename {
                self.surface_rename(&layer);
            }
        }
        // Removing the layer that is on, also one whose keys are being chosen: asked once more.
        if let Some(layer) = self.surface_shown_layer() {
            let mut remove_layer = false;
            ui.horizontal_wrapped(|ui| {
                if self.surface_remove_ask.as_ref() == Some(&layer) {
                    ui.label(look::note(rust_i18n::t!("screen_layer_remove_ask", layer = layer)));
                    remove_layer = ui
                        .add_enabled(!self.surface_waits_for_a_press(), egui::Button::new(rust_i18n::t!("screen_layer_remove_yes").to_string()).small())
                        .clicked();
                    if ui.small_button(rust_i18n::t!("screen_cancel").to_string()).clicked() {
                        self.surface_remove_ask = None;
                    }
                } else {
                    self.surface_remove_ask = None;
                    if ui
                        .add_enabled(!self.surface_waits_for_a_press(), egui::Button::new(rust_i18n::t!("screen_layer_remove").to_string()).small())
                        .on_hover_text(rust_i18n::t!("screen_layer_remove_hover").to_string())
                        .clicked()
                    {
                        self.surface_remove_ask = Some(layer.clone());
                    }
                }
            });
            if remove_layer {
                self.surface_remove_ask = None;
                self.surface_window_cut(WindowCut::RemoveLayer(layer));
            }
        } else {
            self.surface_remove_ask = None;
        }
    }

    /// A layer's key or a swap key being learned: what, the hint, and Cancel. In the
    /// drawing of the panels.
    pub(super) fn render_layer_key_learning(&mut self, ui: &mut egui::Ui) {
        // A layer's way back: in the drawing, by a press or a click.
        if let Some(layer) = self.surface_learning_back.clone() {
            ui.horizontal(|ui| {
                ui.label(rust_i18n::t!("screen_learning").to_string());
                ui.label(RichText::new(layer).strong());
                ui.label(rust_i18n::t!("screen_back_key_hint").to_string());
                if ui.button(rust_i18n::t!("screen_cancel").to_string()).clicked() {
                    self.surface_learning_back = None;
                    self.surface_learn_note.clear();
                }
            });
            return;
        }
        let Some(learning) = self.surface_learning_layer_key.clone() else { return };
        let (target, hint) = match learning {
            LearningKey::Layer(target) => (target, rust_i18n::t!("screen_layer_key_hint").to_string()),
            LearningKey::Swap(first, second) => (format!("{first} / {second}"), rust_i18n::t!("screen_swap_key_hint").to_string()),
        };
        ui.horizontal(|ui| {
            ui.label(rust_i18n::t!("screen_learning").to_string());
            ui.label(RichText::new(target).strong());
            ui.label(hint);
            if ui.button(rust_i18n::t!("screen_cancel").to_string()).clicked() {
                self.surface_learning_layer_key = None;
                self.surface_learning_back = None;
                self.surface_learn_note.clear();
            }
        });
    }

    /// The panels to choose from, in the drawing of the panels: each has its own
    /// layers and its own layer that is on, and the one chosen is the shown one.
    pub(super) fn render_surface_panel_tabs(&mut self, ui: &mut egui::Ui) {
        let panels = self.surface_panels();
        if !panels.contains(&self.surface_shown_panel) {
            if let Some(first) = panels.first() {
                self.surface_shown_panel = first.clone();
            }
        }
        let mut tab_to: Option<String> = None;
        ui.horizontal_wrapped(|ui| {
            ui.label(rust_i18n::t!("screen_panel").to_string());
            for p in &panels {
                if ui.selectable_label(*p == self.surface_shown_panel, self.panel_title(p)).clicked() {
                    tab_to = Some(p.clone());
                }
            }
        });
        if let Some(p) = tab_to {
            self.surface_shown_panel = p;
        }
    }

    /// The layers of the shown panel to switch to, as with their keys, in the
    /// drawing of the panels: the base and each of `layers`, the one that is on (`on`) chosen.
    /// The layer clicked, `Some(None)` for the base.
    pub(super) fn surface_layer_buttons(ui: &mut egui::Ui, on: Option<&String>, layers: &[String]) -> Option<Option<String>> {
        let mut switch_to = None;
        ui.label(rust_i18n::t!("screen_layer").to_string());
        if ui.selectable_label(on.is_none(), rust_i18n::t!("screen_layer_base").to_string()).clicked() {
            switch_to = Some(None);
        }
        for l in layers {
            if ui.selectable_label(on == Some(l), l.as_str()).clicked() {
                switch_to = Some(Some(l.clone()));
            }
        }
        switch_to
    }

    /// The control-surface section of the MIDI tab: only the way to the panel window, where the
    /// panels are set up; and the word when none is there.
    pub(super) fn render_surface_section(&mut self, ui: &mut egui::Ui) {
        super::helpers::rule(ui);
        Self::render_midi_action_section(ui, &rust_i18n::t!("screen_surfaces").to_string());
        if self.surface_modules.is_empty() {
            ui.label(rust_i18n::t!("screen_no_surfaces").to_string());
        }
        ui.horizontal(|ui| {
            if ui
                .selectable_label(self.surface_window_open, rust_i18n::t!("screen_panel_window").to_string())
                .on_hover_text(rust_i18n::t!("screen_panel_window_hover").to_string())
                .clicked()
            {
                if self.surface_window_open {
                    self.close_surface_window();
                } else {
                    self.surface_window_open = true;
                }
            }
        });
    }

    /// Learning on the panel itself, in the drawing: a function picked, then Learn, and the
    /// control moved on the panel takes it in the layer that is on; with an N4 Pro on the panel
    /// also on a new place of the layer's swipe list. While it learns, what it learns and Cancel.
    /// Not while anything else waits for a press or a click.
    pub(super) fn render_learn_on_the_panel(&mut self, ui: &mut egui::Ui) {
        let base = rust_i18n::t!("screen_layer_base").to_string();
        if self.surface_learning {
            ui.horizontal_wrapped(|ui| {
                ui.label(rust_i18n::t!("screen_learning").to_string());
                ui.label(RichText::new(self.radio_named(self.surface_learn_action.label())).strong());
                ui.label(format!("({})", self.surface_shown_layer().as_deref().unwrap_or(base.as_str())));
                if self.surface_learn_new_place {
                    ui.label(rust_i18n::t!("screen_new_place_hint").to_string());
                } else {
                    ui.label(rust_i18n::t!("screen_move_panel_control_hint").to_string());
                }
                if ui.button(rust_i18n::t!("screen_cancel").to_string()).clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    self.surface_learning = false;
                    self.surface_learn_new_place = false;
                    self.surface_learn_note.clear();
                }
            });
            return;
        }
        if self.surface_window_busy() {
            return;
        }
        ui.horizontal_wrapped(|ui| {
            ui.label(rust_i18n::t!("screen_add").to_string());
            let names = self.radio_names();
            egui::ComboBox::from_id_salt("surface_learn_action")
                .selected_text(self.radio_named(self.surface_learn_action.label()))
                .width(280.0)
                .show_ui(ui, |ui| {
                    Self::render_midi_action_picker(ui, &mut self.surface_learn_action, names, true);
                });
            if ui
                .add_enabled(!self.surface_modules.is_empty(), egui::Button::new(rust_i18n::t!("screen_learn").to_string()))
                .on_hover_text(rust_i18n::t!("screen_learn_hover").to_string())
                .clicked()
                && self.surface_start_waiting("learning started")
            {
                self.surface_learning = true;
            }
            // On a panel with an N4 Pro: the same function on a new place of the layer's swipe list.
            let n4 = self.surface_panel_members(&self.surface_shown_panel.clone()).iter().any(|m| {
                self.surface_modules.iter().any(|x| x.0 == *m && x.1 == sdr_remote_surface::masterhub::Module::N4Pro)
            });
            if n4
                && ui
                    .button(rust_i18n::t!("screen_learn_new_place").to_string())
                    .on_hover_text(rust_i18n::t!("screen_learn_new_place_hover").to_string())
                    .clicked()
                && self.surface_start_waiting("learning started")
            {
                self.surface_learning = true;
                self.surface_learn_new_place = true;
            }
        });
    }

    /// At the base: a swap key between two new pages (each a layer of the base), named here and
    /// learned at once. In the drawing.
    pub(super) fn render_swap_row(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.label(rust_i18n::t!("screen_swap").to_string());
            ui.add(egui::TextEdit::singleline(&mut self.surface_new_swap.0).desired_width(80.0).hint_text(rust_i18n::t!("screen_swap_first").to_string()));
            ui.add(egui::TextEdit::singleline(&mut self.surface_new_swap.1).desired_width(80.0).hint_text(rust_i18n::t!("screen_swap_second").to_string()));
            if ui
                .add_enabled(!self.surface_modules.is_empty(), egui::Button::new("+").small())
                .on_hover_text(rust_i18n::t!("screen_swap_hover").to_string())
                .clicked()
            {
                let (first, second) = (self.surface_new_swap.0.trim().to_string(), self.surface_new_swap.1.trim().to_string());
                if SurfaceConfig::layer_name_fits(&first) && SurfaceConfig::layer_name_fits(&second) && first != second {
                    if self.surface_start_waiting("learning started") {
                        self.surface_learning_layer_key = Some(LearningKey::Swap(first, second));
                        self.surface_new_swap = (String::new(), String::new());
                    }
                } else {
                    self.surface_learn_note = rust_i18n::t!("screen_swap_names_bad").to_string();
                }
            }
        });
    }

    /// The assignments of a panel, one block per layer of `blocks` (`None` the base): a layer's way
    /// back, then per control its function, where a turn shows, its inverse and X; a group's key
    /// with Member + (it opens the group wizard) and its members; a layer or swap key. In the
    /// drawing, for the layer that is on.
    pub(super) fn render_mapping_blocks(&mut self, ui: &mut egui::Ui, shown_panel: &str, blocks: &[Option<String>]) {
        let mut remove: Option<usize> = None;
        let mut inverse_set: Option<InverseEdit> = None;
        // Taken out while the table is drawn, put back after it; gone with its mapping.
        let mut editing = self.take_inverse_edit();
        let mut remove_key: Option<usize> = None;
        let mut remove_group: Option<(usize, Option<String>)> = None;
        let mut remove_member: Option<(usize, usize)> = None;
        let mut add_member: Option<String> = None;
        let mut pick: Option<usize> = None;
        let mut remove_back: Option<String> = None;
        let mut learn_back: Option<String> = None;
        let base = rust_i18n::t!("screen_layer_base").to_string();
        let of_panel = |module: &str| self.surface_panel(module) == shown_panel;
        for block in blocks {
            let name = block.as_deref().unwrap_or(base.as_str());
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new(name).strong());
                // A layer's way back: the key that opened it, or one chosen here.
                if let Some(layer) = block {
                    match self.surface_config.back_key(layer, &of_panel).map(|b| (b.module.clone(), b.control.clone())) {
                        Some((module, control)) => {
                            ui.label(format!("{} {} {}", rust_i18n::t!("screen_back_key_of"), self.module_shown(&module), control_shown(&control)));
                            if ui.small_button("X").clicked() {
                                remove_back = Some(layer.clone());
                            }
                        }
                        None => {
                            if ui.small_button(rust_i18n::t!("screen_back_key_learn").to_string()).clicked() {
                                learn_back = Some(layer.clone());
                            }
                        }
                    }
                }
            });
            let rows = self.surface_table_rows(&shown_panel, block.as_deref());
            if rows.is_empty() {
                ui.label(RichText::new(rust_i18n::t!("screen_layer_no_mappings").to_string()).weak());
                continue;
            }
            egui::Grid::new(("surface_mappings", name)).striped(true).min_col_width(60.0).show(ui, |ui| {
                ui.label(RichText::new(rust_i18n::t!("screen_col_module").to_string()).strong());
                ui.label(RichText::new(rust_i18n::t!("screen_col_control").to_string()).strong());
                ui.label(RichText::new(rust_i18n::t!("screen_col_action").to_string()).strong());
                ui.label(RichText::new(rust_i18n::t!("screen_show_on").to_string()).strong());
                ui.label(RichText::new(rust_i18n::t!("screen_col_inverse").to_string()).strong());
                ui.label("");
                ui.end_row();
                for (i, m) in rows.mappings.iter().map(|&i| (i, &self.surface_config.mappings[i])) {
                    ui.label(self.module_shown(&m.module));
                    ui.label(control_shown(&m.control));
                    ui.label(self.radio_named(m.function.label()));
                    // Only a turning control shows on another screen; a key has its own.
                    if sdr_remote_surface::mapping::turns(&m.control) {
                        let target = self.surface_config.display_in(&m.module, &m.control, m.layer.as_deref()).map(|d| control_shown(&d.screen));
                        if ui.small_button(target.unwrap_or_else(|| "...".to_string())).clicked() {
                            pick = Some(i);
                        }
                    } else {
                        ui.label("");
                    }
                    // A press or a key can be shown the other way round, with a text of its own; not
                    // a PTT (`set_inverse`).
                    if sdr_remote_surface::mapping::turns(&m.control) || m.function.ptt_target().is_some() {
                        ui.label("");
                    } else if let Some(edit) = editing.as_mut().filter(|e| e.is_for(m)) {
                        let resp = ui.add(egui::TextEdit::singleline(&mut edit.text).desired_width(70.0));
                        edit.text.retain(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
                        if resp.lost_focus() {
                            inverse_set = editing.take();
                        } else {
                            resp.request_focus();
                        }
                    } else {
                        let shown = m.inverse.clone().unwrap_or_else(|| "-".to_string());
                        if ui.small_button(shown).on_hover_text(rust_i18n::t!("screen_inverse_hover").to_string()).clicked() {
                            editing = Some(InverseEdit::of(m));
                        }
                    }
                    if ui.small_button("X").clicked() {
                        remove = Some(i);
                    }
                    ui.end_row();
                }
                // A group's key in this block, with its members (the same in every layer it has a
                // key); X takes only this key away.
                for (i, g, k) in rows.group_keys.iter().map(|&(i, j)| (i, &self.surface_config.groups[i], &self.surface_config.groups[i].keys[j])) {
                    ui.label(self.module_shown(&k.module));
                    ui.label(control_shown(&k.control));
                    ui.label(format!("{} {}", rust_i18n::t!("screen_group_key_of"), g.name));
                    if ui.small_button(rust_i18n::t!("screen_member_add").to_string()).on_hover_text(rust_i18n::t!("screen_member_add_hover").to_string()).clicked() {
                        add_member = Some(g.name.clone());
                    }
                    ui.label("");
                    if ui.small_button("X").clicked() {
                        remove_group = Some((i, k.layer.clone()));
                    }
                    ui.end_row();
                    for (j, m) in g.members.iter().enumerate() {
                        ui.label(self.module_shown(&m.knob_module));
                        ui.label(control_shown(&m.knob));
                        ui.label(format!("{}: {}", g.name, self.radio_named(m.function.label())));
                        ui.label(control_shown(&m.screen));
                        ui.label("");
                        if ui.small_button("X").clicked() {
                            remove_member = Some((i, j));
                        }
                        ui.end_row();
                    }
                }
                for (i, k) in rows.layer_keys.iter().map(|&i| (i, &self.surface_config.layer_keys[i])) {
                    ui.label(self.module_shown(&k.module));
                    ui.label(control_shown(&k.control));
                    match &k.other {
                        Some(other) => ui.label(format!("{} {} / {other}", rust_i18n::t!("screen_swap_key_of"), k.target)),
                        None => ui.label(format!("{} {}", rust_i18n::t!("screen_layer_key_of"), k.target)),
                    };
                    ui.label("");
                    ui.label("");
                    if ui.small_button("X").clicked() {
                        remove_key = Some(i);
                    }
                    ui.end_row();
                }
            });
        }
        self.surface_inverse_edit = editing;
        if let Some(edit) = inverse_set {
            self.surface_set_inverse(edit);
        }
        if let Some(i) = remove {
            self.surface_remove_mapping(i);
        }
        if let Some(layer) = remove_back {
            self.surface_window_cut(WindowCut::BackKey(layer));
        }
        if let Some(layer) = learn_back.filter(|_| self.surface_start_waiting("learning started")) {
            self.surface_learning_back = Some(layer);
            self.surface_learn_note = rust_i18n::t!("screen_back_key_hint").to_string();
        }
        if let Some(i) = remove_key {
            self.surface_picking_display = None;
            self.surface_window_cut(WindowCut::LayerKey(i));
        }
        if let Some((i, layer)) = remove_group {
            self.surface_config.remove_group_key(i, layer.as_deref());
            self.save_surface_config();
            self.surface_picking_display = None;
            self.surface_release_ptt("mapping changed");
        }
        if let Some((g, m)) = remove_member {
            self.surface_config.remove_member(g, m);
            self.save_surface_config();
            self.surface_release_ptt("mapping changed");
        }
        if let Some(name) = add_member {
            self.surface_group_wizard_start(Some(name), true);
        }
        if let Some(i) = pick {
            self.surface_start_picking_display(i);
        }
    }

    /// The settings of the panels, above their drawing: per module its name and serial, its
    /// vibration, the ring of the Base, the brightness of its screen and of each LED in the layer
    /// that is on; then the PTT mode, the tuning step of a knob, the RF2K-S antennas and the last
    /// input, which are for every panel. Those of the modules of `panel`.
    pub(super) fn render_surface_settings(&mut self, ui: &mut egui::Ui, panel: &str) {
        let shown = self.surface_modules_of(panel);
        let mut save = false;
        for (serial, module, software_ok) in &shown {
            ui.horizontal(|ui| {
                ui.label(self.module_shown(serial));
                if !software_ok {
                    ui.colored_label(Color32::RED, rust_i18n::t!("screen_surface_no_software_mode").to_string());
                }
            });
            // Kept in the file as chosen, lit, and sent when the panel comes (`send_settings`); the
            // panel does not say what it holds, so nothing is lit before a choice.
            if crate::surface::vibrates(*module) {
                let now = self.surface_config.vibration(serial);
                ui.horizontal(|ui| {
                    ui.label(rust_i18n::t!("screen_vibration").to_string());
                    for (on, key) in [(true, "screen_vibration_on"), (false, "screen_vibration_off")] {
                        let mut button = egui::Button::new(rust_i18n::t!(key).to_string());
                        if now == Some(on) {
                            button = button.fill(Color32::from_rgb(100, 160, 230));
                        }
                        if ui.add(button).on_hover_text(rust_i18n::t!("screen_vibration_hover").to_string()).clicked() && now != Some(on) {
                            self.surface_config.set_vibration(serial, on);
                            save = true;
                        }
                    }
                });
            }
            if *module == Module::Base {
                let mut percent = self.surface_config.base_ring.unwrap_or(100);
                let (changed, rests) = percent_slider(ui, &rust_i18n::t!("screen_base_ring"), &rust_i18n::t!("screen_base_ring_hover"), &mut percent, 0..=100);
                if changed {
                    self.surface_config.base_ring = Some(percent);
                }
                save |= rests;
            }
            if let Some(make) = panel_output::brightness_of_make(*module) {
                let range = sdr_remote_surface::masterhub::SCREEN_BRIGHTNESS;
                let mut percent = self.surface_config.screen_brightness(serial).unwrap_or(make);
                let (changed, rests) = percent_slider(ui, &rust_i18n::t!("screen_brightness"), &rust_i18n::t!("screen_brightness_hover"), &mut percent, range);
                if changed {
                    self.surface_config.set_screen_brightness(serial, percent);
                }
                save |= rests;
            }
            // The brightness of each LED (0-100, in tenths below 1) in the active layer, as its `led`
            // line in the file; a layer without its own shows the one above.
            let Some(sdr_remote_logic::panel_leds::LedRow { turn, count, .. }) = sdr_remote_logic::panel_leds::led_controls(*module) else { continue };
            let layer = self.surface_layer_of(serial);
            ui.horizontal(|ui| {
                ui.label(rust_i18n::t!("screen_led_brightness").to_string());
                ui.label(RichText::new(layer.as_deref().unwrap_or(&rust_i18n::t!("screen_layer_base"))).weak());
                for i in 0..count {
                    let control = format!("{turn}{i}");
                    let mut level = self.surface_config.brightness(serial, &control, layer.as_deref());
                    let speed = if level < 1.0 { 0.01 } else { 0.2 };
                    let resp = ui.add(egui::DragValue::new(&mut level).range(0.0..=100.0).speed(speed).max_decimals(1));
                    if resp.changed() {
                        self.surface_config.set_brightness(layer.as_deref(), serial, &control, level);
                    }
                    if resp.drag_stopped() || resp.lost_focus() || (resp.changed() && !resp.dragged()) {
                        save = true;
                    }
                }
            });
        }
        // Saved when a value is typed or a drag ends, not on every step of a drag.
        if save {
            self.save_surface_config();
        }

        let mut mode_changed = false;
        ui.horizontal(|ui| {
            ui.label("PTT:");
            let mut changed = false;
            if ui.selectable_label(!self.surface_config.ptt_toggle, rust_i18n::t!("screen_push_to_talk").to_string()).clicked() {
                self.surface_config.ptt_toggle = false;
                changed = true;
            }
            if ui.selectable_label(self.surface_config.ptt_toggle, rust_i18n::t!("screen_toggle").to_string()).clicked() {
                self.surface_config.ptt_toggle = true;
                changed = true;
            }
            if changed {
                self.save_surface_config();
                mode_changed = true;
            }
        });
        if mode_changed {
            self.surface_release_ptt("PTT mode changed");
        }
        // The MIDI tab has the same row above, with MIDI's.
        self.render_encoder_step(ui);
        self.render_rf2k_antennas(ui);

        if !self.surface_last_event.is_empty() {
            ui.horizontal(|ui| {
                ui.label(rust_i18n::t!("screen_last_input").to_string());
                ui.monospace(&self.surface_last_event);
            });
        }
    }

    /// The modules of `panel`: the settings and the drawing of one panel take the same.
    pub(super) fn surface_modules_of(&self, panel: &str) -> Vec<(String, Module, bool)> {
        self.surface_modules.iter().filter(|m| self.surface_panel(&m.0) == panel).cloned().collect()
    }
}

pub(super) mod look;
pub(super) mod group_wizard;
pub(super) mod window;
pub(super) mod wizard;

#[cfg(test)]
mod tests {
    use sdr_remote_logic::panel_look::PanelView;
    use sdr_remote_logic::radio_state::RadioView;
    use super::{control_shown, layer_title, next_choice, Module};
    use sdr_remote_logic::panel_frame::way_out_is_here;

    /// Every control of every panel has a name of its own on screen, the kind and its number from
    /// 1: never the file's name, and no two controls of one module the same.
    #[test]
    fn every_control_is_shown_by_its_kind_and_its_number_from_1() {
        for module in Module::ALL {
            let places = sdr_remote_logic::panel_layout::places(module);
            let mut seen = std::collections::HashSet::new();
            for p in &places {
                let shown = control_shown(&p.control);
                assert_ne!(shown, p.control, "{module:?}: {} has a name", p.control);
                assert!(seen.insert(shown.clone()), "{module:?}: {shown} twice");
            }
        }
        assert_eq!(control_shown("key0"), rust_i18n::t!("screen_control_key", n = 1).to_string(), "from 1");
        assert_eq!(control_shown("knobpress12"), rust_i18n::t!("screen_control_knob_press", n = 13).to_string());
        assert_eq!(control_shown("strip3"), rust_i18n::t!("screen_control_zone", n = 4).to_string());
        assert_eq!(control_shown("dial"), rust_i18n::t!("screen_control_dial").to_string());
        for odd in ["knob", "dial0", "something", ""] {
            assert_eq!(control_shown(odd), odd, "none of the kinds: as it is");
        }
    }

    /// The screens to choose in a layer being set up, each with its controls: every key of a
    /// keypad on its own, the dial's turn and press together, none of a module without a screen.
    /// Twice.
    #[test]
    fn a_screen_to_choose_has_its_controls() {
        use sdr_remote_surface::masterhub::Module;
        let file = crate::ui::radio_function_record::settings_file();
        let (mut app, _rx) = crate::ui::radio_function_record::app(&file);
        app.surface_modules = vec![("K1".into(), Module::Keypad, true), ("D1".into(), Module::Dial, true), ("F1".into(), Module::Fader, true)];
        for pass in 0..2 {
            let units = app.surface_screen_units();
            assert_eq!(units.len(), 16, "pass {pass}: {units:?}");
            assert!(units.contains(&("D1".to_string(), "dial".to_string(), vec!["dial".to_string(), "dialpress".to_string()])), "pass {pass}");
            assert!(units.contains(&("K1".to_string(), "key14".to_string(), vec!["key14".to_string()])), "pass {pass}");
            assert!(!units.iter().any(|u| u.0 == "F1"), "pass {pass}");
        }
    }

    /// A key shows the user's picture for its function, on the dial too, and only its own; a
    /// changed picture changes the key; a key whose equipment is not there, or whose antenna the
    /// other port has, shows none.
    #[test]
    fn a_key_shows_the_icon_of_its_function() {
        use sdr_remote_surface::RadioFunction;
        let file = crate::ui::radio_function_record::settings_file();
        let (mut app, _rx) = crate::ui::radio_function_record::app(&file);
        crate::ui::radio_function_record::live(&mut app);
        let dir = std::env::temp_dir().join(format!("tl-key-icon-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let img = image::RgbaImage::from_pixel(8, 8, image::Rgba([200, 0, 0, 255]));
        img.save_with_format(dir.join(format!("{}.png", RadioFunction::ModeCycle.config_key())), image::ImageFormat::Png).unwrap();
        app.surface_icons = super::super::surface_icons::IconShelf::reading_now(dir.clone());
        app.surface_update_outputs();
        let icon = app.key_content(RadioFunction::ModeCycle).icon.expect("the mode cycle's picture");
        assert_eq!(&icon.rgba[..3], &[200, 0, 0]);
        assert!(app.dial_content(RadioFunction::ModeCycle, None).icon.is_some(), "on the dial");
        assert!(app.key_content(RadioFunction::Rx2ModeCycle).icon.is_none(), "only its own");
        // A changed picture is a different key, so it is sent again.
        let before = app.key_content(RadioFunction::ModeCycle);
        let img = image::RgbaImage::from_pixel(12, 12, image::Rgba([0, 200, 0, 255]));
        img.save_with_format(dir.join(format!("{}.png", RadioFunction::ModeCycle.config_key())), image::ImageFormat::Png).unwrap();
        app.surface_update_outputs();
        assert_ne!(app.key_content(RadioFunction::ModeCycle), before, "the changed picture");
        // An antenna the other Amplitec port has shows that, without the antenna's picture.
        let img = image::RgbaImage::from_pixel(8, 8, image::Rgba([0, 0, 200, 255]));
        for f in [RadioFunction::AmplitecA2, RadioFunction::AmplitecA3] {
            img.save_with_format(dir.join(format!("{}.png", f.config_key())), image::ImageFormat::Png).unwrap();
        }
        app.surface_update_outputs();
        assert!(app.amplitec_in_use(RadioFunction::AmplitecA3) && !app.amplitec_in_use(RadioFunction::AmplitecA2));
        assert!(app.key_content(RadioFunction::AmplitecA2).icon.is_some(), "its own antenna");
        assert!(app.key_content(RadioFunction::AmplitecA3).icon.is_none(), "in use: no picture");
        app.connected = false;
        assert!(!app.available(RadioFunction::ModeCycle));
        assert!(app.key_content(RadioFunction::ModeCycle).icon.is_none(), "not there: no picture");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A key with an inverse: grey with its text while its function is off, the picture greyed and
    /// the picture named as the text over it; as without an inverse while on. A knob whose
    /// press has an inverse shows the same look on its screen while that press is off, its value
    /// in between while it turns. Twice through, each way.
    #[test]
    fn an_inverse_key_shows_its_text_while_off() {
        use sdr_remote_logic::panel_leds::{LED_MAPPED, LED_ON};
        use sdr_remote_surface::masterhub::Module;
        use sdr_remote_surface::RadioFunction;
        let file = crate::ui::radio_function_record::settings_file();
        let (mut app, _rx) = crate::ui::radio_function_record::app(&file);
        crate::ui::radio_function_record::live(&mut app);
        let dir = std::env::temp_dir().join(format!("tl-inverse-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let img = image::RgbaImage::from_pixel(8, 8, image::Rgba([0, 0, 200, 255]));
        for name in [RadioFunction::Rx1Audio.config_key(), RadioFunction::VfoAVolume.config_key(), "mute"] {
            img.save_with_format(dir.join(format!("{name}.png")), image::ImageFormat::Png).unwrap();
        }
        app.surface_icons = super::super::surface_icons::IconShelf::reading_now(dir.clone());
        let (config, unread) = sdr_remote_surface::mapping::SurfaceConfig::parse(
            "masterhub:P1:key0:rx1_audio\ninverse:P1:key0:MUTE\n\
             masterhub:K1:knob0:vfo_a_volume\nmasterhub:K1:knobpress0:rx1_audio\ninverse:K1:knobpress0:MUTE\n\
             display:K1:knob0:P1:key1\n",
        );
        assert!(unread.is_empty(), "{unread:?}");
        app.surface_config = config;
        app.surface_modules = vec![("P1".into(), Module::Keypad, true), ("K1".into(), Module::Knob, true)];
        app.surface_update_outputs();
        let mute = app.surface_icons.get_named("MUTE").expect("the mute picture");
        for _ in 0..2 {
            app.rx1_enabled = false;
            let key = app.screen_content_at("P1", "key0", None);
            assert_eq!((key.value.as_str(), key.bar, key.icon_off, key.colour), ("MUTE", None, true, super::KEY_OFF), "off: {key:?}");
            assert_eq!(key.overlay.as_ref().map(|i| i.id), Some(mute.id), "the mute picture over it");
            let knob = app.screen_content_at("P1", "key1", None);
            assert_eq!((knob.value.as_str(), knob.bar, knob.icon_off, knob.colour), ("MUTE", None, true, super::KEY_OFF), "the knob's screen: {knob:?}");
            assert_eq!(knob.title, app.key_content(RadioFunction::VfoAVolume).title, "still the volume's");
            app.rx1_enabled = true;
            let key = app.screen_content_at("P1", "key0", None);
            assert!(key.value != "MUTE" && !key.icon_off && key.overlay.is_none() && key.colour == super::KEY_ON, "on: {key:?}");
            assert_eq!(app.screen_content_at("P1", "key1", None), app.key_content(RadioFunction::VfoAVolume), "the volume as it is");
        }
        // A key of a radio that said nothing yet keeps showing the knob shown on it, and without the
        // inverse: whether it is off is not known.
        let (config, unread) = sdr_remote_surface::mapping::SurfaceConfig::parse(
            "masterhub:P1:key0:radio2_split\ninverse:P1:key0:MUTE\nmasterhub:K1:knob0:radio2_volume\ndisplay:K1:knob0:P1:key0\n",
        );
        assert!(unread.is_empty(), "{unread:?}");
        let keypad = std::mem::replace(&mut app.surface_config, config);
        for _ in 0..2 {
            app.state_heard = [false; 3];
            assert_eq!(app.screen_content_at("P1", "key0", None), app.key_content(RadioFunction::Radio2Volume), "not said yet");
            app.state_heard = [true; 3];
            assert_eq!(app.screen_content_at("P1", "key0", None).value, "MUTE", "said, and off");
        }
        app.surface_config = keypad;
        // The dial: its turn's screen with its press's look, not while it turns; its press's own
        // function the other way round.
        let (config, unread) = sdr_remote_surface::mapping::SurfaceConfig::parse(
            "masterhub:D1:dial:vfo_a_volume\nmasterhub:D1:dialpress:rx1_audio\ninverse:D1:dialpress:MUTE\n",
        );
        assert!(unread.is_empty(), "{unread:?}");
        let keypad = std::mem::replace(&mut app.surface_config, config);
        let long_ago = std::time::Instant::now().checked_sub(super::SHOW_MOVED_FOR * 2);
        for _ in 0..2 {
            app.rx1_enabled = false;
            let rest = app.dial_screen(super::DEVICE, "D1", "dial", None, RadioFunction::VfoAVolume, long_ago);
            assert_eq!((rest.value.as_str(), rest.icon_off, rest.colour), ("MUTE", true, super::KEY_OFF), "at rest: {rest:?}");
            let turning = app.dial_screen(super::DEVICE, "D1", "dial", None, RadioFunction::VfoAVolume, Some(std::time::Instant::now()));
            assert_eq!(turning, app.dial_content(RadioFunction::VfoAVolume, Some(std::time::Instant::now())), "turning: the volume");
            let press = app.dial_screen(super::DEVICE, "D1", "dialpress", None, RadioFunction::Rx1Audio, None);
            assert_eq!((press.value.as_str(), press.icon_off), ("MUTE", true), "its press: {press:?}");
            app.rx1_enabled = true;
            let rest = app.dial_screen(super::DEVICE, "D1", "dial", None, RadioFunction::VfoAVolume, long_ago);
            assert_eq!(rest, app.dial_content(RadioFunction::VfoAVolume, long_ago), "sound on: the volume");
        }
        // A press whose function has no on or off shows nothing of its inverse.
        assert!(app.surface_config.set_in(None, super::DEVICE, "D1", "dialpress", RadioFunction::ModeCycle));
        assert!(app.surface_config.set_inverse(None, "D1", "dialpress", Some("MUTE")));
        let rest = app.dial_screen(super::DEVICE, "D1", "dial", None, RadioFunction::VfoAVolume, long_ago);
        assert_eq!(rest, app.dial_content(RadioFunction::VfoAVolume, long_ago), "no on or off: the volume");
        // A knob's LED: lit while there is sound, its press with an inverse or without.
        let (config, unread) = sdr_remote_surface::mapping::SurfaceConfig::parse(
            "masterhub:K2:knob0:vfo_a_volume\nmasterhub:K2:knobpress0:rx1_audio\ninverse:K2:knobpress0:MUTE\n",
        );
        assert!(unread.is_empty(), "{unread:?}");
        app.surface_config = config;
        app.surface_modules = vec![("K2".into(), Module::Knob, true)];
        let led = |app: &mut crate::ui::SdrRemoteApp, sound: bool| {
            app.rx1_enabled = sound;
            app.surface_update_outputs();
            app.surface_memory.sent.leds.get("K2").expect("sent")[0]
        };
        for _ in 0..2 {
            let (muted, sounding) = (led(&mut app, false), led(&mut app, true));
            assert_eq!((muted.0, sounding.0), (LED_MAPPED, LED_ON));
            assert!(app.surface_config.set_inverse(None, "K2", "knobpress0", None));
            assert_eq!((led(&mut app, false), led(&mut app, true)), (muted, sounding), "the same without");
            assert!(app.surface_config.set_inverse(None, "K2", "knobpress0", Some("MUTE")));
        }
        app.surface_modules = vec![("P1".into(), Module::Keypad, true), ("K1".into(), Module::Knob, true)];
        app.surface_config = keypad;
        // Turned and then pressed: what the press did shows at once, through the outputs.
        for _ in 0..2 {
            app.rx1_enabled = false;
            super::panel_input::note_moved(&mut app, "K1", "knob0", super::InputValue::Relative(1));
            app.surface_update_outputs();
            let sent = |app: &crate::ui::SdrRemoteApp| app.surface_memory.sent.screens.get(&("P1".to_string(), 1)).expect("sent").value.clone();
            assert_ne!(sent(&app), "MUTE", "turning: the volume");
            super::panel_input::note_moved(&mut app, "K1", "knobpress0", super::InputValue::Press(false));
            app.surface_update_outputs();
            assert_ne!(sent(&app), "MUTE", "a release changes nothing");
            super::panel_input::note_moved(&mut app, "K1", "knobpress0", super::InputValue::Press(true));
            app.surface_update_outputs();
            assert_eq!(sent(&app), "MUTE", "pressed");
        }
        // One key for both: the knob's volume shows on a key that mutes. Sound on: the volume as
        // it is; muted: grey, its picture greyed, the mute over it; turned meanwhile: the volume.
        let (config, unread) = sdr_remote_surface::mapping::SurfaceConfig::parse(
            "masterhub:P1:key1:rx1_audio\ninverse:P1:key1:MUTE\nmasterhub:K1:knob0:vfo_a_volume\ndisplay:K1:knob0:P1:key1\n",
        );
        assert!(unread.is_empty(), "{unread:?}");
        let keypad = std::mem::replace(&mut app.surface_config, config);
        app.surface_memory.moved.clear();
        let volume = app.key_content(RadioFunction::VfoAVolume);
        for _ in 0..2 {
            app.rx1_enabled = true;
            super::panel_input::note_moved(&mut app, "P1", "key1", super::InputValue::Press(true));
            assert_eq!(app.screen_content_at("P1", "key1", None), volume, "sound on: the volume");
            super::panel_input::note_moved(&mut app, "K1", "knob0", super::InputValue::Relative(1));
            app.rx1_enabled = false;
            super::panel_input::note_moved(&mut app, "P1", "key1", super::InputValue::Press(true));
            app.surface_update_outputs();
            let key = app.surface_memory.sent.screens.get(&("P1".to_string(), 1)).expect("sent").clone();
            assert_eq!((key.title.as_str(), key.value.as_str(), key.icon_off, key.colour), (volume.title.as_str(), "MUTE", true, super::KEY_OFF), "{key:?}");
            assert_eq!((key.icon.map(|i| i.id), key.overlay.map(|i| i.id)), (volume.icon.as_ref().map(|i| i.id), Some(mute.id)));
            super::panel_input::note_moved(&mut app, "K1", "knob0", super::InputValue::Relative(1));
            app.surface_update_outputs();
            let key = app.surface_memory.sent.screens.get(&("P1".to_string(), 1)).expect("sent").clone();
            assert_eq!((key.value, key.icon_off), (volume.value.clone(), false), "turned while muted: the volume");
        }
        app.surface_config = keypad;
        // A turn whose equipment is not there says so, muted or not.
        assert!(app.surface_config.set_in(None, super::DEVICE, "K1", "knob0", RadioFunction::Rx2NrLevel));
        for (there, shown) in [(true, Some("MUTE".to_string())), (false, None)] {
            app.rx2_present = there;
            assert_eq!(app.available(RadioFunction::Rx2NrLevel), there);
            assert_eq!(app.muted_by_press(super::DEVICE, "K1", "knob0", None, RadioFunction::Rx2NrLevel), shown);
        }
        app.rx2_present = true;
        assert!(app.surface_config.set_in(None, super::DEVICE, "K1", "knob0", RadioFunction::VfoAVolume));
        // Without its inverse the key is as before.
        app.rx1_enabled = false;
        assert!(app.surface_config.set_inverse(None, "P1", "key0", None));
        assert_eq!(app.screen_content_at("P1", "key0", None), app.key_content(RadioFunction::Rx1Audio));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The mute shows only where it belongs, on what is really sent: not over a member of a group
    /// on the dial, not from a press or on a key whose equipment is not there, not over "in use",
    /// and not for a knob whose module is gone; a press of the dial ends the turn of another
    /// control shown there. Twice through where a state goes there and back.
    #[test]
    fn a_mute_shows_only_where_it_belongs() {
        use sdr_remote_surface::masterhub::Module;
        use sdr_remote_surface::RadioFunction;
        let file = crate::ui::radio_function_record::settings_file();
        let (mut app, _rx) = crate::ui::radio_function_record::app(&file);
        crate::ui::radio_function_record::live(&mut app);
        let take = |app: &mut crate::ui::SdrRemoteApp, text: &str| {
            let (config, unread) = sdr_remote_surface::mapping::SurfaceConfig::parse(text);
            assert!(unread.is_empty(), "{unread:?}");
            app.surface_config = config;
            app.surface_memory.moved.clear();
        };
        let sent = |app: &mut crate::ui::SdrRemoteApp, module: &str, screen: u8| {
            app.surface_update_outputs();
            let c = app.surface_memory.sent.screens.get(&(module.to_string(), screen)).expect("sent").clone();
            (c.title, c.value)
        };
        let title = |app: &crate::ui::SdrRemoteApp, f: RadioFunction| app.key_content(f).title;
        let all = vec![("P1".to_string(), Module::Keypad, true), ("D1".to_string(), Module::Dial, true), ("K1".to_string(), Module::Knob, true)];
        app.surface_modules = all.clone();
        app.rx1_enabled = false;

        // A dial in a group does the member's function; its press mutes another.
        take(&mut app, "masterhub:D1:dial:vfo_a_volume\nmasterhub:D1:dialpress:rx1_audio\ninverse:D1:dialpress:MUTE\n\
                        group:G:P1:key0\nmember:G:D1:dial:D1:dial:vfo_b_volume\n");
        for _ in 0..2 {
            assert_eq!(sent(&mut app, "D1", 0), (title(&app, RadioFunction::VfoAVolume), "MUTE".to_string()), "the group off");
            app.surface_groups_on.toggle(&app.surface_config, "G");
            let member = sent(&mut app, "D1", 0);
            assert_eq!(member.0, title(&app, RadioFunction::VfoBVolume), "the group on: the member");
            assert_ne!(member.1, "MUTE", "not muted by a press of something else");
            app.surface_groups_on.toggle(&app.surface_config, "G");
        }

        // Another control shown on the dial: a press of the dial ends its turn, a release not.
        take(&mut app, "masterhub:D1:dialpress:rx1_audio\ninverse:D1:dialpress:MUTE\nmasterhub:K1:knob0:drive\ndisplay:K1:knob0:D1:dial\n");
        for _ in 0..2 {
            super::panel_input::note_moved(&mut app, "K1", "knob0", super::InputValue::Relative(1));
            super::panel_input::note_moved(&mut app, "D1", "dialpress", super::InputValue::Press(false));
            assert_eq!(sent(&mut app, "D1", 0).0, title(&app, RadioFunction::Drive), "turned");
            super::panel_input::note_moved(&mut app, "D1", "dialpress", super::InputValue::Press(true));
            assert_eq!(sent(&mut app, "D1", 0).1, "MUTE", "pressed");
        }

        // A key with an inverse and a knob shown on it: the knob's volume only while the knob is
        // there; of two, the one that is there.
        let key = "masterhub:P1:key1:rx1_audio\ninverse:P1:key1:MUTE\nmasterhub:K9:knob0:drive\ndisplay:K9:knob0:P1:key1\n";
        take(&mut app, key);
        for _ in 0..2 {
            app.surface_modules = all.clone();
            assert_eq!(sent(&mut app, "P1", 1), (title(&app, RadioFunction::Rx1Audio), "MUTE".to_string()), "its knob is gone");
            app.surface_modules.push(("K9".to_string(), Module::Knob, true));
            assert_eq!(sent(&mut app, "P1", 1), (title(&app, RadioFunction::Drive), "MUTE".to_string()), "its knob is there");
        }
        app.surface_modules = all.clone();
        take(&mut app, &format!("{key}masterhub:K1:knob0:vfo_a_volume\ndisplay:K1:knob0:P1:key1\n"));
        assert_eq!(sent(&mut app, "P1", 1).0, title(&app, RadioFunction::VfoAVolume), "the first that is there");

        // A link of the file from another panel's module does not show.
        let s6 = ("S6".to_string(), Module::StreonorS6, true);
        take(&mut app, "masterhub:P1:key1:rx1_audio\ninverse:P1:key1:MUTE\nstreonor:S6:knob0:drive\ndisplay:S6:knob0:P1:key1\n");
        app.surface_modules.push(s6);
        assert_ne!(app.surface_panel("S6"), app.surface_panel("P1"));
        assert_eq!(sent(&mut app, "P1", 1), (title(&app, RadioFunction::Rx1Audio), "MUTE".to_string()), "of another panel");
        app.surface_modules = all.clone();

        // Not connected: "not there", as without an inverse, and back.
        for _ in 0..2 {
            app.connected = false;
            assert_eq!(app.screen_content_at("P1", "key1", None), app.key_content(RadioFunction::Rx1Audio), "not there");
            app.connected = true;
            assert_eq!(sent(&mut app, "P1", 1).1, "MUTE", "there again");
        }

        // A press whose equipment is not there mutes nothing.
        take(&mut app, "masterhub:K1:knob0:vfo_a_volume\nmasterhub:K1:knobpress0:rx2_nr_toggle\ninverse:K1:knobpress0:NR_UIT\n");
        app.rx2_nr_level = 0;
        for (there, shown) in [(true, Some("NR_UIT".to_string())), (false, None)] {
            app.rx2_present = there;
            assert_eq!(app.muted_by_press(super::DEVICE, "K1", "knob0", None, RadioFunction::VfoAVolume), shown);
        }
        app.rx2_present = true;

        // An antenna the other port has says so, with an inverse and a knob shown on it too.
        take(&mut app, "masterhub:P1:key1:amplitec_a3\ninverse:P1:key1:UIT\nmasterhub:P1:key2:amplitec_a3\n\
                        inverse:P1:key2:UIT\nmasterhub:K1:knob0:vfo_a_volume\ndisplay:K1:knob0:P1:key1\n");
        assert!(app.amplitec_in_use(RadioFunction::AmplitecA3));
        for key in ["key1", "key2"] {
            assert_eq!(app.screen_content_at("P1", key, None), app.key_content(RadioFunction::AmplitecA3), "{key}: in use");
        }
        // A function without an on and off keeps its own screen.
        assert!(app.surface_config.set_in(None, super::DEVICE, "P1", "key1", RadioFunction::ModeCycle));
        assert!(app.surface_config.set_inverse(None, "P1", "key1", Some("UIT")));
        assert_eq!(app.screen_content_at("P1", "key1", None), app.key_content(RadioFunction::ModeCycle), "no on or off");
    }

    /// Renaming and removing on a panel's tab touch that panel's layer only: an S6 and an N4 Pro
    /// with layers of the same names, both in a layer, the N4's with a view, a carousel, an LED, a
    /// group key and a member in them. The S6's renamed there and back twice, then its sub layer
    /// removed: the S6 goes along (into the layer above when its own goes), the N4 stays in its
    /// layer and every line of it stays as it was. Twice, each from the file again.
    #[test]
    fn the_window_renames_and_removes_its_own_panels_layer_only() {
        use sdr_remote_surface::masterhub::Module;
        let file = crate::ui::radio_function_record::settings_file();
        let (mut app, _rx) = crate::ui::radio_function_record::app(&file);
        let text = "option:layered_displays:1\noption:keep_by_choice:1\n\
             streonor:S6:key0:nr_toggle\nn4pro:N4:key0:nr_toggle\n\
             layerkey:S6:button0:RX1\nlayerkey:N4:key9:RX1\n\
             in:RX1:streonor:S6:key1:mode_usb\nin:RX1:n4pro:N4:key1:mode_lsb\n\
             in:RX1:layerkey:S6:key2:RX1/sub\nin:RX1:layerkey:N4:key2:RX1/sub\n\
             in:RX1/sub:streonor:S6:key3:mode_am\nin:RX1/sub:n4pro:N4:key3:mode_fm\n\
             in:RX1:view:N4:key1:spectrum\nin:RX1/sub:led:N4:knob0:40\n\
             carousel:n4pro:N4:knob3:off:RX1,RX1/sub\n\
             in:RX1/sub:group:G:N4:key4\nmember:G:N4:knob1:N4:key5:vfo_a_tune\n";
        let other_lines = |app: &crate::ui::SdrRemoteApp| {
            let mut l: Vec<String> = app.surface_config.to_text().lines().filter(|l| l.contains("N4")).map(str::to_string).collect();
            l.sort();
            l
        };
        let layers = |app: &crate::ui::SdrRemoteApp, panel: &str| app.surface_config.layers_of(&|m| app.surface_panel(m) == panel);
        for pass in 0..2 {
            let (config, unread) = sdr_remote_surface::mapping::SurfaceConfig::parse(text);
            assert!(unread.is_empty(), "{unread:?}");
            app.surface_config = config;
            app.surface_modules = vec![("S6".into(), Module::StreonorS6, true), ("N4".into(), Module::N4Pro, true)];
            let (s6, n4) = (app.surface_panel("S6"), app.surface_panel("N4"));
            assert_ne!(s6, n4);
            app.surface_layers.insert(s6.clone(), "RX1/sub".into());
            app.surface_layers.insert(n4.clone(), "RX1/sub".into());
            app.surface_shown_panel = s6.clone();
            let (n4_layers, n4_before) = (layers(&app, &n4), other_lines(&app));
            assert_eq!(n4_layers, ["RX1", "RX1/sub"]);
            for (from, to) in [("RX1", "X"), ("X", "RX1"), ("RX1", "X"), ("X", "RX1")] {
                app.surface_rename_layer = to.to_string();
                app.surface_rename(from);
                assert_eq!(layers(&app, &s6), [to.to_string(), format!("{to}/sub")], "pass {pass}: the S6's renamed");
                assert_eq!(app.surface_layers.get(&s6).cloned(), Some(format!("{to}/sub")), "pass {pass}: the S6 goes along");
                assert_eq!((layers(&app, &n4), other_lines(&app)), (n4_layers.clone(), n4_before.clone()), "pass {pass}: the N4's as they were");
                assert_eq!(app.surface_layers.get(&n4).map(String::as_str), Some("RX1/sub"), "pass {pass}: the N4 stays in its layer");
            }
            app.surface_remove("RX1/sub");
            assert_eq!(layers(&app, &s6), ["RX1"], "pass {pass}: the S6's sub layer gone");
            assert_eq!(app.surface_layers.get(&s6).map(String::as_str), Some("RX1"), "pass {pass}: the S6 into the layer above");
            assert_eq!((layers(&app, &n4), other_lines(&app)), (n4_layers, n4_before), "pass {pass}: the N4's sub layer stays");
            assert_eq!(app.surface_layers.get(&n4).map(String::as_str), Some("RX1/sub"), "pass {pass}: the N4 stays in it");
        }
    }

    /// Removing a layer under a name that is no layer of the panel (a carousel's `A/B`, no `A` on
    /// the N4, an `A` on the S6) sends the panel in it to the base, not into an `A` it does not
    /// have: `A/B` goes, `C` stays, no `A` comes on the N4, and the S6 is as it was. Twice, each
    /// from the file again.
    #[test]
    fn removing_a_layer_goes_to_the_layer_above_that_the_panel_has() {
        use sdr_remote_surface::masterhub::Module;
        let file = crate::ui::radio_function_record::settings_file();
        let (mut app, _rx) = crate::ui::radio_function_record::app(&file);
        for pass in 0..2 {
            let (config, unread) = sdr_remote_surface::mapping::SurfaceConfig::parse(
                "option:layered_displays:1\noption:keep_by_choice:1\n\
                 n4pro:N4:key0:nr_toggle\ncarousel:n4pro:N4:knob0:on:A/B,C\nin:A/B:n4pro:N4:key1:mode_usb\n\
                 streonor:S6:key0:nr_toggle\nlayerkey:S6:button0:A\n",
            );
            assert!(unread.is_empty(), "{unread:?}");
            app.surface_config = config;
            app.surface_modules = vec![("S6".into(), Module::StreonorS6, true), ("N4".into(), Module::N4Pro, true)];
            let n4 = app.surface_panel("N4");
            app.surface_layers.insert(n4.clone(), "A/B".into());
            app.surface_shown_panel = n4.clone();
            let s6_before = app.surface_config.to_text().lines().filter(|l| l.contains("S6")).map(str::to_string).collect::<Vec<_>>();
            app.surface_remove("A/B");
            assert_eq!(app.surface_layers.get(&n4), None, "pass {pass}: the N4 in the base");
            assert_eq!(app.surface_config.layers_of(&|m| m == "N4"), ["C"], "pass {pass}: A/B gone, C stays, no A on the N4");
            let s6_after = app.surface_config.to_text().lines().filter(|l| l.contains("S6")).map(str::to_string).collect::<Vec<_>>();
            assert_eq!(s6_after, s6_before, "pass {pass}: the S6 as it was");
        }
    }

    /// A panel's tab lists its own lines only, in the base and in a layer whose name another
    /// panel has too: an S6 and an N4 Pro with an RX1 each, their mappings, group keys and layer
    /// keys there; each tab in turn, twice.
    #[test]
    fn the_window_lists_its_own_panels_lines_only() {
        use sdr_remote_surface::masterhub::Module;
        let file = crate::ui::radio_function_record::settings_file();
        let (mut app, _rx) = crate::ui::radio_function_record::app(&file);
        let (config, unread) = sdr_remote_surface::mapping::SurfaceConfig::parse(
            "option:layered_displays:1\noption:keep_by_choice:1\n\
             streonor:S6:key0:nr_toggle\nn4pro:N4:key0:nr_toggle\n\
             layerkey:S6:button0:RX1\nlayerkey:N4:key9:RX1\n\
             in:RX1:streonor:S6:key1:mode_usb\nin:RX1:n4pro:N4:key1:mode_lsb\n\
             in:RX1:layerkey:S6:key2:RX1/sub\nin:RX1:layerkey:N4:key2:RX1/sub\n\
             in:RX1:group:G6:S6:key4\nin:RX1:group:G4:N4:key4\n",
        );
        assert!(unread.is_empty(), "{unread:?}");
        app.surface_config = config;
        app.surface_modules = vec![("S6".into(), Module::StreonorS6, true), ("N4".into(), Module::N4Pro, true)];
        let modules = |app: &crate::ui::SdrRemoteApp, panel: &str, block: Option<&str>| {
            let rows = app.surface_table_rows(panel, block);
            let cfg = &app.surface_config;
            let mut m: Vec<String> = rows
                .mappings
                .iter()
                .map(|&i| cfg.mappings[i].module.clone())
                .chain(rows.group_keys.iter().map(|&(i, j)| cfg.groups[i].keys[j].module.clone()))
                .chain(rows.layer_keys.iter().map(|&i| cfg.layer_keys[i].module.clone()))
                .collect();
            m.sort();
            m
        };
        for pass in 0..2 {
            for own in ["S6", "N4"] {
                let panel = app.surface_panel(own);
                assert_eq!(modules(&app, &panel, Some("RX1")), [own; 3], "pass {pass}: RX1 on the tab of the {own}");
                assert_eq!(modules(&app, &panel, None), [own; 2], "pass {pass}: the base on the tab of the {own}");
                assert!(app.surface_table_rows(&panel, Some("RX1/sub")).is_empty(), "pass {pass}: nothing in RX1/sub");
            }
        }
    }

    /// An inverse text being typed goes with its mapping: along when its layer is renamed, gone
    /// when the mapping goes or gets another function.
    #[test]
    fn an_inverse_text_being_typed_goes_with_its_mapping() {
        use super::InverseEdit;
        use sdr_remote_surface::RadioFunction;
        let file = crate::ui::radio_function_record::settings_file();
        let (mut app, _rx) = crate::ui::radio_function_record::app(&file);
        let (config, unread) = sdr_remote_surface::mapping::SurfaceConfig::parse("layerkey:P1:key0:A\nin:A:masterhub:P1:key1:rx1_audio\n");
        assert!(unread.is_empty(), "{unread:?}");
        app.surface_config = config;
        app.surface_inverse_edit = Some(InverseEdit::of(&app.surface_config.mappings[0]));
        app.surface_window.inverse = Some(InverseEdit::of(&app.surface_config.mappings[0]));
        for (from, to) in [("A", "B"), ("B", "A")] {
            app.surface_rename_layer = to.to_string();
            app.surface_rename(from);
            // In the list and in the drawing alike.
            for edit in [app.surface_inverse_edit.as_ref(), app.surface_window.inverse.as_ref()] {
                let edit = edit.expect("still typing");
                assert_eq!(edit.layer.as_deref(), Some(to));
                assert!(edit.stands(&app.surface_config), "renamed to {to}");
            }
        }
        app.surface_window.inverse = None;
        // Taken up by the table and put back; dropped for good when the mapping is another or gone.
        for gone in ["another function", "removed"] {
            app.surface_inverse_edit.as_mut().expect("still typing").text = "MUTE".to_string();
            let edit = app.take_inverse_edit().expect("its mapping is there");
            assert_eq!(edit.text, "MUTE");
            app.surface_inverse_edit = Some(edit);
            if gone == "removed" {
                app.surface_config.remove(0);
            } else {
                assert!(app.surface_config.set_in(Some("A"), super::DEVICE, "P1", "key1", RadioFunction::NrToggle));
            }
            assert!(app.take_inverse_edit().is_none() && app.surface_inverse_edit.is_none(), "{gone}");
            assert!(app.surface_config.set_in(Some("A"), super::DEVICE, "P1", "key1", RadioFunction::Rx1Audio));
            assert!(app.take_inverse_edit().is_none(), "{gone}: back again, nothing typed");
            app.surface_inverse_edit = Some(InverseEdit::of(&app.surface_config.mappings[0]));
        }
    }

    /// A text put on from one place lets the other place's text for the same mapping go, so the
    /// list cannot write its older text over it when it loses focus; a text for another mapping
    /// stays. From the drawing and from the list, twice.
    #[test]
    fn a_text_put_on_in_one_place_is_not_written_over_from_the_other() {
        use super::InverseEdit;
        let file = crate::ui::radio_function_record::settings_file();
        let (mut app, _rx) = crate::ui::radio_function_record::app(&file);
        // key1 in A, and four that differ from it in one thing only: the layer, the module, the
        // control, the function.
        let (config, unread) = sdr_remote_surface::mapping::SurfaceConfig::parse(
            "layerkey:P1:key0:A\nlayerkey:P2:key0:A\nin:A:masterhub:P1:key1:rx1_audio\nin:A:masterhub:P1:key2:mute_all\n\
             in:B:masterhub:P1:key1:rx1_audio\nin:A:masterhub:P2:key1:rx1_audio\nin:A:masterhub:P1:key3:rx1_audio\n",
        );
        assert!(unread.is_empty(), "{unread:?}");
        app.surface_config = config;
        let find = |app: &crate::ui::SdrRemoteApp, layer: Option<&str>, module: &str, k: &str| {
            InverseEdit::of(app.surface_config.mappings.iter().find(|m| m.layer.as_deref() == layer && m.module == module && m.control == k).expect("a mapping"))
        };
        let of = |app: &crate::ui::SdrRemoteApp, k: &str| find(app, Some("A"), "P1", k);
        // The function: key1 as typed before it took another one.
        let others = |app: &crate::ui::SdrRemoteApp| {
            let mut before = of(app, "key1");
            before.function = RadioFunction::MuteAll;
            [find(app, Some("B"), "P1", "key1"), find(app, Some("A"), "P2", "key1"), find(app, Some("A"), "P1", "key3"), before]
        };
        let inverse = |app: &crate::ui::SdrRemoteApp| {
            app.surface_config.mappings.iter().find(|m| m.layer.as_deref() == Some("A") && m.module == "P1" && m.control == "key1").and_then(|m| m.inverse.clone())
        };
        for pass in 0..2 {
            for from_the_drawing in [true, false] {
                let at = format!("pass {pass}, from the drawing {from_the_drawing}");
                app.surface_inverse_edit = Some(of(&app, "key1"));
                app.surface_window.inverse = Some(of(&app, "key1"));
                let mut edit = if from_the_drawing { app.take_window_inverse() } else { app.take_inverse_edit() }.expect("typing");
                edit.text = "MUTE".to_string();
                app.surface_set_inverse(edit);
                assert_eq!(inverse(&app).as_deref(), Some("MUTE"), "{at}");
                assert!(app.surface_inverse_edit.is_none() && app.surface_window.inverse.is_none(), "{at}: the other one gone");
                // One that differs in one thing only stays, in the place the text does not come from.
                for (i, other) in others(&app).into_iter().enumerate() {
                    if from_the_drawing { app.surface_inverse_edit = Some(other); } else { app.surface_window.inverse = Some(other); }
                    let mut edit = of(&app, "key1");
                    edit.text = "MUTE".to_string();
                    app.surface_set_inverse(edit);
                    let stays = if from_the_drawing { app.surface_inverse_edit.take() } else { app.surface_window.inverse.take() };
                    assert!(stays.is_some(), "{at}: the {i}th other stays");
                }
                // Another mapping's text being typed stays.
                app.surface_inverse_edit = Some(of(&app, "key2"));
                app.surface_window.inverse = Some(of(&app, "key1"));
                let mut edit = app.take_window_inverse().expect("typing");
                edit.text.clear();
                app.surface_set_inverse(edit);
                assert_eq!(inverse(&app), None, "{at}: emptied");
                assert!(app.surface_inverse_edit.as_ref().is_some_and(|e| e.control == "key2"), "{at}: key2's stays");
                app.surface_inverse_edit = None;
            }
        }
    }

    /// A layer's key and a group's key show the user's picture with their name, in any layer and
    /// whatever the case; without one as before. A function with a picture shows its short label,
    /// a key of one mode that mode first, without one the whole label; twice through, as the
    /// pictures come and go.
    #[test]
    fn a_layer_and_a_group_show_a_picture_of_their_name() {
        use sdr_remote_surface::masterhub::Module;
        use sdr_remote_surface::RadioFunction;
        let file = crate::ui::radio_function_record::settings_file();
        let (mut app, _rx) = crate::ui::radio_function_record::app(&file);
        crate::ui::radio_function_record::live(&mut app);
        let dir = std::env::temp_dir().join(format!("tl-layer-icon-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        app.surface_icons = super::super::surface_icons::IconShelf::reading_now(dir.clone());
        let (config, unread) = sdr_remote_surface::mapping::SurfaceConfig::parse(
            "layerkey:P1:key0:menu\nin:menu:layerkey:P1:key1:menu/RF2K-S\ngroup:Amplitec:P1:key2\nmasterhub:P1:key3:ultrabeam_sync\nmasterhub:P1:key4:mode_usb\ninverse:P1:key4:OTHER\n",
        );
        assert!(unread.is_empty(), "{unread:?}");
        app.surface_config = config;
        app.surface_modules = vec![("P1".to_string(), Module::Keypad, true)];
        let names = ["menu", "rf2k-s", "amplitec", "ultrabeam_sync", "radio1_mode_usb", "mode_usb", "other"];
        let sent_icon = |app: &crate::ui::SdrRemoteApp, screen: u8| {
            app.surface_memory.sent.screens.get(&("P1".to_string(), screen)).expect("sent").icon.as_ref().map(|x| x.id)
        };
        // The key of one mode with an inverse, its mode on and off: what is sent to it.
        let usb = |app: &mut crate::ui::SdrRemoteApp, mode: u8| {
            app.mode = mode;
            app.surface_update_outputs();
            let c = &app.surface_memory.sent.screens[&("P1".to_string(), 4)];
            (c.title.clone(), c.value.clone(), c.value_first, c.icon.is_some(), c.overlay.is_some())
        };
        let text = |s: &str| s.to_string();
        let mode = |app: &crate::ui::SdrRemoteApp| {
            let c = app.key_content(RadioFunction::Radio1ModeUsb);
            (c.title, c.value, c.value_first)
        };
        for _ in 0..2 {
            app.surface_update_outputs();
            for screen in [0u8, 2, 3, 4] {
                assert_eq!(sent_icon(&app, screen), None, "key{screen}: none, or taken off the key again");
            }
            for _ in 0..2 {
                assert_eq!(usb(&mut app, 1), (text("Mode USB"), String::new(), false, false, false));
                assert_eq!(usb(&mut app, 0), (text("Mode USB"), text("OTHER"), false, false, false));
            }
            let bare = [app.layer_key_content("menu", "P1"), app.layer_key_content("menu/RF2K-S", "P1"), app.group_key_content("Amplitec"), app.key_content(RadioFunction::UltrabeamSync)];
            assert!(bare.iter().all(|c| c.icon.is_none()), "{bare:?}");
            assert_eq!(bare[3].title, "Ultrabeam Sync");
            assert_eq!(mode(&app), ("Radio1 Mode USB".to_string(), String::new(), false));
            std::fs::create_dir_all(&dir).unwrap();
            for name in names {
                image::RgbaImage::from_pixel(8, 8, image::Rgba([0, 0, 200, 255])).save_with_format(dir.join(format!("{name}.png")), image::ImageFormat::Png).unwrap();
            }
            app.surface_update_outputs();
            let shown = [app.layer_key_content("menu", "P1"), app.layer_key_content("menu/RF2K-S", "P1"), app.group_key_content("Amplitec"), app.key_content(RadioFunction::UltrabeamSync)];
            let ids: std::collections::HashSet<u64> = shown.iter().map(|c| c.icon.as_ref().expect("its picture").id).collect();
            assert_eq!(ids.len(), 4, "each its own");
            let titles: Vec<&str> = shown.iter().map(|c| c.title.as_str()).collect();
            assert_eq!(titles, ["menu", "RF2K-S", "Amplitec", "Sync"]);
            assert_eq!(mode(&app), ("Radio1 Mode".to_string(), "USB".to_string(), true));
            for (with, without) in shown.iter().zip(&bare) {
                assert_eq!((&with.value, with.colour), (&without.value, without.colour), "only the picture is new");
            }
            // On the keys as they are sent: the layer key, the group key and the function.
            for (screen, i) in [(0u8, 0usize), (2, 2), (3, 3)] {
                assert_eq!(sent_icon(&app, screen), shown[i].icon.as_ref().map(|x| x.id), "key{screen}");
            }
            // The mode stays readable when the inverse text takes the place of the value.
            for _ in 0..2 {
                assert_eq!(usb(&mut app, 1), (text("Mode"), text("USB"), true, true, false));
                assert_eq!(usb(&mut app, 0), (text("Mode USB"), text("OTHER"), false, true, true));
            }
            // A layer renamed: its key loses the old name's picture and takes the new name's.
            app.surface_rename_layer = "Extra".to_string();
            app.surface_rename("menu");
            app.surface_update_outputs();
            assert_eq!(sent_icon(&app, 0), None, "the old name's file is still there");
            std::fs::copy(dir.join("amplitec.png"), dir.join("extra.png")).unwrap();
            app.surface_update_outputs();
            let extra = sent_icon(&app, 0);
            assert!(extra.is_some() && extra != shown[0].icon.as_ref().map(|x| x.id), "the new name's");
            app.surface_rename_layer = "menu".to_string();
            app.surface_rename("Extra");
            app.surface_update_outputs();
            assert_eq!(sent_icon(&app, 0), shown[0].icon.as_ref().map(|x| x.id), "and back");
            std::fs::remove_dir_all(&dir).unwrap();
        }
    }

    /// A Yaesu's keys name the radio that is in the slot, whichever slot it is, also after another
    /// one came in; not a radio the server has not named, nor two of the same type.
    #[test]
    fn a_yaesu_key_names_the_radio() {
        use sdr_remote_core::protocol::RADIO_MODEL_UNKNOWN;
        use sdr_remote_surface::RadioFunction;
        let file = crate::ui::radio_function_record::settings_file();
        let (mut app, _rx) = crate::ui::radio_function_record::app(&file);
        crate::ui::radio_function_record::live(&mut app);
        let functions = [RadioFunction::Radio1ModeUsb, RadioFunction::YaesuPtt, RadioFunction::Radio2BandUp, RadioFunction::Radio2Ptt, RadioFunction::VfoATune];
        let cases = [
            ((RADIO_MODEL_UNKNOWN, RADIO_MODEL_UNKNOWN), ["Radio1 Mode USB", "Radio1 PTT", "Radio2 Band Up", "Radio2 PTT"]),
            ((0, 1), ["FT991A Mode USB", "FT991A PTT", "FTX-1 Band Up", "FTX-1 PTT"]),
            ((1, 0), ["FTX-1 Mode USB", "FTX-1 PTT", "FT991A Band Up", "FT991A PTT"]),
            ((0, 0), ["Radio1 Mode USB", "Radio1 PTT", "Radio2 Band Up", "Radio2 PTT"]),
            ((0, RADIO_MODEL_UNKNOWN), ["FT991A Mode USB", "FT991A PTT", "Radio2 Band Up", "Radio2 PTT"]),
            ((200, 1), ["Radio1 Mode USB", "Radio1 PTT", "FTX-1 Band Up", "FTX-1 PTT"]),
        ];
        for _ in 0..2 {
            for ((first, second), want) in cases {
                (app.yaesu_model, app.yaesu2_model) = (first, second);
                assert!(functions.iter().all(|f| app.available(*f)));
                let titles: Vec<String> = functions.iter().map(|f| app.key_content(*f).title).collect();
                assert_eq!(titles[..4], want, "{first} {second}");
                assert_eq!(titles[4], RadioFunction::VfoATune.label(), "not the SDR");
                assert_eq!(app.ptt_power_content(RadioFunction::YaesuPtt).title, want[1], "while it transmits");
            }
        }
    }

    /// A panel with a swap key starts on its first page, once: going home after that stays home,
    /// a panel without one stays on its base, and a panel seen later starts on its own.
    #[test]
    fn a_panel_starts_on_the_first_page_once() {
        use sdr_remote_surface::masterhub::Module;
        let file = crate::ui::radio_function_record::settings_file();
        let (mut app, _rx) = crate::ui::radio_function_record::app(&file);
        let (config, unread) = sdr_remote_surface::mapping::SurfaceConfig::parse(
            "option:layered_displays:1\nswapkey:PANELSER:button0:P1:P2\nswapkey:PANELSER:button1:P3:P4\nlayerkey:K1:key1:menu\n",
        );
        assert!(unread.is_empty(), "{unread:?}");
        app.surface_config = config;
        app.surface_modules.push(("PANELSER".to_string(), Module::StreonorS6, true));
        app.surface_modules.push(("K1".to_string(), Module::Keypad, true));
        let s6 = super::panel_name(Module::StreonorS6, "PANELSER");
        let hub = super::panel_name(Module::Keypad, "K1");
        app.surface_start_pages();
        assert_eq!(app.surface_layer_of_panel(&s6).as_deref(), Some("P1"), "the first page of the first swap key");
        assert_eq!(app.surface_layer_of_panel(&hub), None, "no swap key: the base");
        app.surface_set_layer(&s6, None, "");
        app.surface_start_pages();
        assert_eq!(app.surface_layer_of_panel(&s6), None, "home stays home");
        app.surface_started.clear();
        app.surface_start_pages();
        assert_eq!(app.surface_layer_of_panel(&s6).as_deref(), Some("P1"), "seen anew");
        // The frame's checks leave page 2 on, twice.
        app.surface_set_layer(&s6, Some("P2".to_string()), "");
        for _ in 0..2 {
            app.surface_drop_layers_without_key();
            app.surface_start_pages();
            assert_eq!(app.surface_layer_of_panel(&s6).as_deref(), Some("P2"), "page 2 stays");
        }
        // Renamed while it is on: the panel follows, and the frame's check leaves it on.
        app.surface_rename_layer = "Q2".to_string();
        app.surface_rename("P2");
        assert_eq!(app.surface_layer_of_panel(&s6).as_deref(), Some("Q2"));
        app.surface_drop_layers_without_key();
        assert_eq!(app.surface_layer_of_panel(&s6).as_deref(), Some("Q2"), "still on after the frame");
        app.surface_rename_layer = "P2".to_string();
        app.surface_rename("Q2");
        // Taken off: home; put back: page 1 again.
        app.surface_modules.retain(|m| m.0 != "PANELSER");
        app.surface_drop_layers_without_key();
        app.surface_start_pages();
        assert_eq!(app.surface_layer_of_panel(&s6), None, "off: home");
        app.surface_modules.push(("PANELSER".to_string(), Module::StreonorS6, true));
        app.surface_drop_layers_without_key();
        app.surface_start_pages();
        assert_eq!(app.surface_layer_of_panel(&s6).as_deref(), Some("P1"), "back: page 1");
    }

    /// A swap key is learned only on the panel the window shows; a page may have the name of another
    /// panel's layer, which is another layer and stays as it is. Twice.
    #[test]
    fn a_swap_key_is_learned_on_its_own_panel() {
        use sdr_remote_surface::masterhub::Module;
        let file = crate::ui::radio_function_record::settings_file();
        let (mut app, _rx) = crate::ui::radio_function_record::app(&file);
        let (config, unread) = sdr_remote_surface::mapping::SurfaceConfig::parse(
            "option:layered_displays:1\noption:keep_by_choice:1\nmasterhub:K1:key0:ptt\nlayerkey:K1:key1:menu\nin:menu:masterhub:K1:key3:mode_usb\n",
        );
        assert!(unread.is_empty(), "{unread:?}");
        app.surface_config = config;
        app.surface_modules.push(("PANELSER".to_string(), Module::StreonorS6, true));
        app.surface_modules.push(("K1".to_string(), Module::Keypad, true));
        app.surface_shown_panel = super::panel_name(Module::StreonorS6, "PANELSER");
        let swaps = |app: &crate::ui::SdrRemoteApp| app.surface_config.layer_keys.iter().filter(|k| k.other.is_some()).count();
        for pass in 0..2 {
            let before = swaps(&app);
            app.surface_learn_swap_key("K1", "key2", "X", "Y");
            assert_eq!(swaps(&app), before, "pass {pass}: a key of another panel than the tab's");
            app.surface_learn_swap_key("PANELSER", "button0", "menu", "X");
            assert_eq!(swaps(&app), 1, "pass {pass}: a page named as the MasterHub's layer");
            assert_eq!(app.surface_config.layers_of(&|m| m == "PANELSER"), ["X", "menu"], "pass {pass}");
            assert_eq!(app.surface_config.function_of("masterhub", "K1", "key3", Some("menu")), Some(sdr_remote_surface::RadioFunction::ModeUsb), "pass {pass}: the MasterHub's menu as it was");
            assert_eq!(app.surface_config.slot("masterhub", "K1", "key1", Some("menu")), Some(sdr_remote_surface::mapping::Slot::LayerKey("menu".into())), "pass {pass}: still its way back");
        }
    }

    /// The three keys that show a frequency each show their own receiver's.
    #[test]
    fn a_frequency_key_shows_its_own_receiver() {
        use sdr_remote_surface::RadioFunction::{Rx1ShowFrequency, Rx2ShowFrequency, Vrx1ShowFrequency, Vrx2ShowFrequency};
        let file = crate::ui::radio_function_record::settings_file();
        let (mut app, _rx) = crate::ui::radio_function_record::app(&file);
        app.frequency_hz = 14_200_000;
        (app.rx2_frequency_hz, app.state_heard) = (7_100_000, [true; 3]);
        app.vrx1_freq_hz = 3_700_000;
        app.vrx2_freq_hz = 10_120_000;
        for (f, hz) in [(Rx1ShowFrequency, 14_200_000), (Rx2ShowFrequency, 7_100_000), (Vrx1ShowFrequency, 3_700_000), (Vrx2ShowFrequency, 10_120_000)] {
            assert_eq!(app.value_text(f), Some(crate::ui::helpers::format_frequency(hz)), "{f:?}");
        }
    }

    use sdr_remote_surface::mapping::SurfaceConfig;

    /// A key to choose goes keep, empty, keep, ...; its first press keeps it.
    #[test]
    fn a_key_to_choose_goes_keep_then_empty() {
        assert!(next_choice(None));
        assert!(!next_choice(Some(true)));
        assert!(next_choice(Some(false)));
    }

    /// The way out of a layer is the key of its first layer, or a carousel that reaches it, on a
    /// module that is here; home needs none.
    #[test]
    fn the_way_out_is_the_first_key() {
        let mut c = SurfaceConfig::default();
        assert!(c.set_layer_key(None, "P1", "key11", "Audio"));
        assert!(c.set_layer_key(Some("Audio"), "P2", "key5", "Audio/Spectrum"));
        assert!(way_out_is_here(&c, None, &[], &|_| true));
        assert!(way_out_is_here(&c, Some("Audio/Spectrum"), &["P1"], &|_| true));
        assert!(!way_out_is_here(&c, Some("Audio/Spectrum"), &["P2"], &|_| true), "only the first layer's key counts");
        assert!(!way_out_is_here(&c, Some("Audio"), &[], &|_| true));
        // Both pages of a swap key have their key, the second one too.
        assert!(c.set_swap_key("S6", "button0", "P1", "P2"));
        for page in ["P1", "P2"] {
            assert!(way_out_is_here(&c, Some(page), &["S6"], &|_| true), "{page}");
            assert!(!way_out_is_here(&c, Some(page), &[], &|_| true), "{page}: its module gone");
        }
        assert_eq!(layer_title("Audio/Spectrum"), "Spectrum");
        assert_eq!(layer_title("Audio"), "Audio");
        // A layer only a carousel reaches has the carousel as its way out, and only while the
        // carousel's module is here: with it gone there is none, back again there is. Also from a
        // layer under one in its list, and from the first layer above one in it. Twice.
        let mut c = SurfaceConfig::default();
        assert!(c.set_carousel("n4pro", "N4", "knob0", &["A".to_string(), "B/C".to_string()]));
        for pass in 0..2 {
            for layer in ["A", "A/D", "B/C", "B/C/E", "B"] {
                assert!(way_out_is_here(&c, Some(layer), &["N4"], &|_| true), "pass {pass}: {layer}");
                assert!(!way_out_is_here(&c, Some(layer), &["N5"], &|_| true), "pass {pass}: {layer} with the carousel's module gone");
                assert!(way_out_is_here(&c, Some(layer), &["N5", "N4"], &|_| true), "pass {pass}: {layer} with it back");
            }
            assert!(!way_out_is_here(&c, Some("F"), &["N4"], &|_| true), "pass {pass}: a layer it does not reach");
        }
        // A carousel switched by a key of another module is a way out only while that module is
        // here too: without it the carousel could not be switched on again. Twice.
        let mut c = SurfaceConfig::default();
        assert!(c.set_carousel("masterhub", "R1", "roller0", &["A".to_string()]));
        assert!(c.set_carousel_switch("R1", Some(("P1".to_string(), "key2".to_string()))));
        for pass in 0..2 {
            assert!(way_out_is_here(&c, Some("A"), &["R1", "P1"], &|_| true), "pass {pass}");
            assert!(!way_out_is_here(&c, Some("A"), &["R1"], &|_| true), "pass {pass}: its switch's module gone");
            assert!(!way_out_is_here(&c, Some("A"), &["P1"], &|_| true), "pass {pass}: its own module gone");
        }
        // One name on two panels: each panel's way out is its own key, not the other's.
        let mut c = SurfaceConfig::default();
        assert!(c.set_layer_key(None, "S6", "button0", "RX1"));
        assert!(c.set_layer_key(None, "N4", "key9", "RX1"));
        for pass in 0..2 {
            assert!(way_out_is_here(&c, Some("RX1"), &["S6", "N4"], &|m| m == "N4"), "pass {pass}");
            assert!(!way_out_is_here(&c, Some("RX1"), &["S6"], &|m| m == "N4"), "pass {pass}: the N4 gone, the S6's key is no way out of its RX1");
            assert!(way_out_is_here(&c, Some("RX1"), &["S6"], &|m| m == "S6"), "pass {pass}");
        }
        // A back key on one panel: the other panel still goes out with its own opener.
        assert!(c.set_back_key("RX1", "S6", "key5"));
        assert!(way_out_is_here(&c, Some("RX1"), &["N4"], &|m| m == "N4"), "the S6's back key is not the N4's");
        assert!(!way_out_is_here(&c, Some("RX1"), &["N4"], &|m| m == "S6"), "the S6 gone");
    }

    /// The groups are tidied after every round of input, so a group made again or sharing a knob
    /// after a change goes off (the model's `tidy` is tested there; this is that it is called).
    #[test]
    fn the_groups_are_tidied_every_frame() {
        let src = include_str!("surface_screen.rs");
        let body = &src[src.find("fn process_surface_events(").unwrap()..];
        let body = &body[..body.find("\n    }\n").unwrap()];
        assert_eq!(body.matches("panel_frame::after_events(self)").count(), 1);
        assert!(
            body.find("panel_frame::after_events(self)").unwrap() < body.find("self.surface_update_outputs();").unwrap(),
            "before the screens are drawn"
        );
        let frame = include_str!("../../../sdr-remote-logic/src/panel_frame.rs");
        let after = &frame[frame.find("pub fn after_events(").unwrap()..];
        let after = &after[..after.find("\n}\n").unwrap()];
        assert_eq!(after.matches("groups.tidy(config)").count(), 1);
    }

    /// The drawing says it was drawn before anything else, so what only it shows of learning
    /// stays on another tab (`process_surface_events`); the window opens in one place and closes in
    /// one; closing it drops a text being typed in it; and each row of chips leaves the scroll bar
    /// its room. This is that they are called.
    #[test]
    fn the_drawing_says_it_was_drawn_and_leaves_the_bar_its_room() {
        let src = include_str!("surface_screen/window.rs");
        let drawing = &src[src.find("fn render_surface_drawing(").unwrap()..];
        let drawing = &drawing[..drawing.find("\n    }\n").unwrap()];
        assert_eq!(drawing.matches("self.surface_window.shown = true;").count(), 1);
        assert!(drawing[drawing.find("{\n").unwrap() + 2..].starts_with("        self.surface_window.shown = true;"), "first");
        // Both ways out of the window go by the one close: its close button and the tab's button.
        let window = &src[src.find("fn render_surface_window(").unwrap()..];
        let window = &window[..window.find("\n    }\n").unwrap()];
        assert_eq!(window.matches("|app| app.close_surface_window()").count(), 1, "the close button");
        let close = &src[src.find("fn close_surface_window(").unwrap()..];
        let close = &close[..close.find("\n    }\n").unwrap()];
        assert!(close.contains("self.surface_window.moving = None;") && close.contains("self.surface_window.inverse = None;"), "closing drops what it held");
        assert!(close.contains("self.surface_window_init_applied = false;"), "placed again when opened again");
        // Closed only there, once (and opened only by the tab's button), in the code of every file of the screens and not in these tests
        // that quote it; spaces left out, so `open=false` is seen too. Not seen: `^=`, `= !open`,
        // `= <a variable>`, `mem::take`. The field is private to `ui`, so no file outside `src/ui` can write it.
        let mut files = Vec::new();
        sdr_remote_core::source_text::rust_files(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src").join("ui"), &mut files);
        let closers: Vec<(String, usize)> = files
            .iter()
            .map(|f| (f.file_name().unwrap().to_string_lossy().to_string(), sdr_remote_core::source_text::production_code(&std::fs::read_to_string(f).unwrap()).replace(' ', "").matches("surface_window_open=false").count()))
            .filter(|(_, n)| *n > 0)
            .collect();
        assert_eq!(closers, [("window.rs".to_string(), 1)], "closed only there, once");
        // And opened in one place: the tab's button.
        let openers: Vec<(String, usize)> = files
            .iter()
            .map(|f| (f.file_name().unwrap().to_string_lossy().to_string(), sdr_remote_core::source_text::production_code(&std::fs::read_to_string(f).unwrap()).replace(' ', "").matches("surface_window_open=true").count()))
            .filter(|(_, n)| *n > 0)
            .collect();
        assert_eq!(openers, [("surface_screen.rs".to_string(), 1)], "opened only by the tab's button, once");
        assert!(close.contains("self.surface_window_open = false;"), "by the close");
        let tab = sdr_remote_core::source_text::production_code(include_str!("surface_screen.rs"));
        assert_eq!(tab.matches("self.close_surface_window();").count(), 1, "the tab's button");
        let room = &src[src.find("fn room_for_chips(").unwrap()..];
        let room = &room[..room.find("\n}\n").unwrap()];
        assert!(room.contains("ui.available_width() - ui.spacing().scroll.bar_width"));
        let calls = src.matches("chip_rows(&widths, ").count();
        assert_eq!((calls, src.matches("chip_rows(&widths, room_for_chips(ui), gap)").count()), (2, 2), "both rows");
    }

    use sdr_remote_surface::RadioFunction;
    use std::time::{Duration, Instant};

    /// Three presses within two seconds start learning, a slow third does not, the count starts
    /// again after it, and it works twice in a row.
    #[test]
    fn three_quick_presses_of_the_dial_start_learning() {
        let t0 = Instant::now();
        let ms = |n: u64| t0 + Duration::from_millis(n);
        let mut c = Vec::new();
        assert!(!super::dial_clicks(&mut c, ms(0)));
        assert!(!super::dial_clicks(&mut c, ms(500)));
        assert!(super::dial_clicks(&mut c, ms(1000)), "the third within 2 s");
        assert!(!super::dial_clicks(&mut c, ms(1100)), "a fourth starts a new count");
        assert!(!super::dial_clicks(&mut c, ms(1200)));
        assert!(super::dial_clicks(&mut c, ms(1300)), "and learns again");
        let mut c = Vec::new();
        assert!(!super::dial_clicks(&mut c, ms(0)));
        assert!(!super::dial_clicks(&mut c, ms(1000)));
        assert!(!super::dial_clicks(&mut c, ms(2100)), "the first is too long ago");
        assert!(super::dial_clicks(&mut c, ms(2500)));
    }

    /// A panel file with lines this build does not know has one copy, as it was, however often it is
    /// read; a file written later has its own.
    #[test]
    fn a_file_with_unknown_lines_is_copied_once() {
        let dir = std::env::temp_dir().join(format!("thetislink-keep-copy-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("panels.conf");
        let at = |secs| std::time::UNIX_EPOCH + std::time::Duration::from_secs(secs);
        for (n, secs) in [(1, 1_800_000_000u64), (2, 1_800_000_060)] {
            let text = format!("masterhub:P1:key0:ptt\nmasterhub:P1:key{n}:a_function_of_later\n");
            std::fs::write(&path, &text).unwrap();
            std::fs::File::options().write(true).open(&path).unwrap().set_modified(at(secs)).unwrap();
            for _ in 0..2 {
                let (config, unread) = super::super::SdrRemoteApp::read_surface_config(&path);
                assert!(!unread, "it was read");
                assert_eq!(config.mappings.len(), 1, "the line it knows");
                let files: Vec<String> = std::fs::read_dir(&dir).unwrap().map(|f| std::fs::read_to_string(f.unwrap().path()).unwrap()).collect();
                assert_eq!(files.len(), n + 1, "the file and {n} copies");
                assert_eq!(files.iter().filter(|f| **f == text).count(), 2, "this one and its copy");
            }
        }
        // Another file of the same second has a copy of its own, made by the save if it was not yet.
        let third = "masterhub:P1:key0:ptt\nmasterhub:P1:key3:a_function_of_later\n";
        let saved = "masterhub:P1:key1:ptt\n";
        for _ in 0..2 {
            std::fs::write(&path, third).unwrap();
            std::fs::File::options().write(true).open(&path).unwrap().set_modified(at(1_800_000_060)).unwrap();
            let copy = super::replace_surface_file(&path, saved, false).unwrap().expect("says where the copy is");
            assert_eq!(std::fs::read_to_string(copy).unwrap(), third);
            assert_eq!(std::fs::read_to_string(&path).unwrap(), saved);
            let copies = std::fs::read_dir(&dir).unwrap().filter(|f| std::fs::read_to_string(f.as_ref().unwrap().path()).unwrap() == third).count();
            assert_eq!((copies, std::fs::read_dir(&dir).unwrap().count()), (1, 4));
        }
        super::super::SdrRemoteApp::read_surface_config(&path);
        assert_eq!(super::replace_surface_file(&path, "masterhub:P1:key2:ptt\n", false).unwrap(), None);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 4, "every line known: no copy");
        // One that is not text at all is copied as it is.
        std::fs::write(&path, b"masterhub:P1:key0:ptt\n\xff\n").unwrap();
        std::fs::File::options().write(true).open(&path).unwrap().set_modified(at(1_800_000_180)).unwrap();
        super::replace_surface_file(&path, saved, false).unwrap();
        let copied = std::fs::read_dir(&dir).unwrap().filter(|f| std::fs::read(f.as_ref().unwrap().path()).unwrap().contains(&0xff)).count();
        assert_eq!((copied, std::fs::read_to_string(&path).unwrap().as_str()), (1, saved));
        // No copy can be made: the file stays as it is. A name that is taken by a folder is passed over.
        std::fs::write(&path, third).unwrap();
        std::fs::File::options().write(true).open(&path).unwrap().set_modified(at(1_800_000_120)).unwrap();
        let name = super::keep_copy(&path, third.as_bytes()).unwrap();
        std::fs::remove_file(&name).unwrap();
        for n in 1..100 {
            let taken = if n == 1 { name.clone() } else { name.with_file_name(format!("{}-{n}.conf", name.file_stem().unwrap().to_string_lossy())) };
            assert!(super::replace_surface_file(&path.with_file_name("none.conf"), saved, false).is_ok(), "no file yet");
            std::fs::create_dir(taken).unwrap();
        }
        let refused = super::replace_surface_file(&path, saved, false).unwrap_err();
        assert!(refused.to_string().contains("no copy could be made"), "{refused}");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), third, "not replaced");
        // Nor one that could not be read at the start, though every line of it is known.
        std::fs::write(&path, "masterhub:P1:key5:ptt\n").unwrap();
        std::fs::File::options().write(true).open(&path).unwrap().set_modified(at(1_800_000_120)).unwrap();
        assert!(super::replace_surface_file(&path, saved, true).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "masterhub:P1:key5:ptt\n", "not replaced");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A save replaces the file whole or not at all: nothing of the new one is left next to it, and a
    /// file that cannot be read or replaced stays, with what is said about it.
    #[test]
    fn a_save_is_whole_or_not_at_all() {
        let dir = std::env::temp_dir().join(format!("thetislink-whole-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("panels.conf");
        for text in ["masterhub:P1:key0:ptt\n", "masterhub:P1:key1:ptt\n"] {
            super::replace_surface_file(&path, text, false).unwrap();
            assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
            assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1, "only the file itself");
        }
        // The new one cannot be written: the old one is as it was.
        let whole = dir.join("panels.conf.new");
        std::fs::create_dir(&whole).unwrap();
        assert!(super::replace_surface_file(&path, "masterhub:P1:key2:ptt\n", false).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "masterhub:P1:key1:ptt\n");
        std::fs::remove_dir(&whole).unwrap();
        // Nor when another program holds the old one: nothing of the new one is left either, and once
        // it lets go the next save goes.
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            const FILE_SHARE_READ: u32 = 1;
            let held = std::fs::File::options().read(true).share_mode(FILE_SHARE_READ).open(&path).unwrap();
            assert!(super::replace_surface_file(&path, "masterhub:P1:key2:ptt\n", false).is_err());
            assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
            drop(held);
            super::replace_surface_file(&path, "masterhub:P1:key1:ptt\n", false).unwrap();
        }
        // One that cannot be read (a folder here): said so, and nothing is left behind.
        let folder = dir.join("folder.conf");
        std::fs::create_dir(&folder).unwrap();
        let refused = super::replace_surface_file(&folder, "masterhub:P1:key2:ptt\n", false).unwrap_err();
        assert!(refused.to_string().contains("could not be read"), "{refused}");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// While the dial learns: a release always goes on, its own press stops it, only a PTT press
    /// is learned (and so does not transmit), anything else does nothing.
    #[test]
    fn what_each_input_does_while_the_dial_learns() {
        use super::DialLearnStep::*;
        use sdr_remote_surface::InputValue::*;
        let ptt = Some(RadioFunction::YaesuPtt);
        assert_eq!(super::dial_learn_step(false, Press(false), ptt), Pass);
        assert_eq!(super::dial_learn_step(true, Press(false), None), Pass, "its own release too");
        assert_eq!(super::dial_learn_step(true, Press(true), ptt), Stop);
        assert_eq!(super::dial_learn_step(false, Press(true), ptt), Learn(RadioFunction::YaesuPtt));
        assert_eq!(super::dial_learn_step(false, Press(true), Some(RadioFunction::NrToggle)), Ignore);
        assert_eq!(super::dial_learn_step(false, Press(true), None), Ignore);
        assert_eq!(super::dial_learn_step(false, Relative(1), ptt), Ignore);
        assert_eq!(super::dial_learn_step(false, Absolute(0.5), ptt), Ignore);
    }

    /// Only a dial press that is a PTT or does nothing counts toward learning.
    #[test]
    fn only_a_ptt_or_empty_dial_press_learns() {
        use super::Slot;
        assert!(super::dial_press_learns(None));
        assert!(super::dial_press_learns(Some(&Slot::Function(RadioFunction::Radio2Ptt))));
        assert!(!super::dial_press_learns(Some(&Slot::Function(RadioFunction::NrToggle))));
        assert!(!super::dial_press_learns(Some(&Slot::LayerKey("menu".into()))));
        assert!(!super::dial_press_learns(Some(&Slot::Group("volume".into()))));
    }

    /// Learning shows its seconds rounded up and is over after ten.
    #[test]
    fn learning_on_the_dial_lasts_ten_seconds() {
        let t0 = Instant::now();
        assert_eq!(super::dial_learn_left(t0, t0), Some(10));
        assert_eq!(super::dial_learn_left(t0, t0 + Duration::from_millis(9_100)), Some(1));
        assert_eq!(super::dial_learn_left(t0, t0 + Duration::from_secs(10)), None);
    }

    /// The SDR's bar is its watts on the meter's scale; a Yaesu's is its PO share, no watts.
    #[test]
    fn the_power_bar_of_each_transmitter() {
        assert_eq!(super::power_bar(0, 50.0, [0, 0]), ("50 W".to_string(), 0.5));
        assert_eq!(super::power_bar(0, 250.0, [9, 9]).1, 1.0);
        assert_eq!(super::power_bar(0, -3.0, [0, 0]), ("0 W".to_string(), 0.0));
        assert_eq!(super::power_bar(1, 0.0, [255, 0]), ("PO 100%".to_string(), 1.0));
        assert_eq!(super::power_bar(2, 80.0, [0, 0]), ("PO".to_string(), 0.0), "no reading, no figure");
        assert_eq!(super::power_bar(1, 0.0, [51, 204]), ("PO 20%".to_string(), 0.2), "radio 1 its own");
        assert_eq!(super::power_bar(2, 0.0, [51, 204]), ("PO 80%".to_string(), 0.8), "radio 2 its own");
    }

    /// A Streonor panel's lines are its own; every other module's, and one that is not here, the
    /// MasterHub's.
    #[test]
    fn each_panel_has_its_own_device_name() {
        use sdr_remote_surface::masterhub::Module;
        let modules = vec![("S6".to_string(), Module::StreonorS6, true), ("K1".to_string(), Module::Keypad, true)];
        assert_eq!(super::device_of(&modules, "S6"), "streonor");
        assert_eq!(super::device_of(&modules, "K1"), "masterhub");
        assert_eq!(super::device_of(&modules, "gone"), "masterhub");
    }

    /// Each layer comes after the one above it and before the next of its own level.
    #[test]
    fn the_layers_come_in_the_order_of_their_tree() {
        let names = ["B", "A-x", "A/2", "A/1/z", "A", "A/1"].map(String::from).to_vec();
        assert_eq!(super::layer_order(names), ["A", "A/1", "A/1/z", "A/2", "A-x", "B"]);
    }
}
