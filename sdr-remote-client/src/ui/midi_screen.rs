// SPDX-License-Identifier: GPL-2.0-or-later
//! MIDI subsystem UI: the per-frame MIDI event pump and the MIDI settings screen
//! (learn/map, action pickers, band-step + VRX-tune actions, volume curve).
//! Extracted verbatim from `ui/screens.rs` - pure relocation, no behaviour change.
//! `pub(super)` keeps the methods callable from the parent module tree.

use super::*;
use crate::ui::controls::frequency::step_on_grid;
use sdr_remote_logic::panel_ptt::only_lets_go;
use sdr_remote_surface::InputValue;

impl SdrRemoteApp {
    pub(super) fn process_midi_events(&mut self) {
        use crate::midi::MidiEvent;

        // MIDI learning lives on the MIDI tab: when it was not drawn last frame, learning stops,
        // so a forgotten learn cannot turn the next MIDI control touched into a mapping unseen.
        if !self.midi_section_shown && self.midi_learn_for.is_some() {
            log::info!("MIDI: learning stopped, the MIDI tab is no longer shown");
            self.midi_learn_for = None;
            self.midi.set_learn_mode(false);
        }
        self.midi_section_shown = false;

        while let Ok(event) = self.midi.event_rx.try_recv() {
            match event {
                MidiEvent::Learn(is_note, channel, number, value) => {
                    self.midi_last_event = format!(
                        "{} ch{} #{} val={}",
                        if is_note { "Note" } else { "CC" },
                        channel + 1, number, value,
                    );
                    // If learning, create the mapping
                    if self.midi_learn_for.is_some() {
                        let mapping = crate::midi::MidiMapping {
                            is_note,
                            channel,
                            number,
                            control_type: if is_note {
                                crate::midi::ControlType::Button
                            } else {
                                // The function's own kind (sdr_remote_surface).
                                crate::midi::ControlType::from_kind(self.midi_learn_action.default_control())
                            },
                            action: self.midi_learn_action,
                        };
                        self.midi.add_mapping(mapping);
                        self.midi_learn_for = None;
                        self.midi.set_learn_mode(false);
                        self.save_full_config();
                    }
                }
                MidiEvent::Button(action, velocity) => {
                    self.midi_last_event = format!("{} {}", self.radio_named(action.label()), if velocity > 0 { "ON" } else { "OFF" });
                    if !self.screen_without_controls() || only_lets_go(action, InputValue::Press(velocity > 0)) {
                        self.run_press(action, velocity > 0);
                    }
                }
                MidiEvent::Slider(..) | MidiEvent::Encoder(..) if self.screen_without_controls() => {}
                MidiEvent::Slider(action, value) => {
                    self.midi_last_event = format!("{} = {}", self.radio_named(action.label()), value);
                    self.run_absolute(action, super::radio_function::fraction_of_128(value));
                }
                MidiEvent::Encoder(action, delta) => {
                    self.midi_last_event = format!("{} delta={}", self.radio_named(action.label()), delta);
                    self.run_relative(action, delta);
                }
            }
        }
    }

    pub(super) fn midi_vrx_tune(&mut self, vrx_id: u8, delta: i8, step_hz: u64) {
        let (current, source) = if vrx_id == 0 {
            (self.vrx1_freq_hz, self.frequency_hz)
        } else {
            (self.vrx2_freq_hz, self.rx2_frequency_hz)
        };
        let ch = if vrx_id == 0 { VrxChannel::Vrx1 } else { VrxChannel::Vrx2 };
        // The centre from the one place that knows it (build 231).
        let (center, _) = self.vrx_ddc_centre(ch);
        // Same boundary as the panel and the server: stop where the audio stops.
        let (min_hz, max_hz) = self.vrx_tune_limits(ch, center);
        let base = if current > 0 { current } else { source }.clamp(min_hz, max_hz);
        let next = step_on_grid(base, delta as i64 * step_hz as i64, step_hz as u64, min_hz, max_hz);
        if vrx_id == 0 {
            self.vrx1_freq_hz = next;
            let _ = self.cmd_tx.send(Command::SetVrxFrequency(next));
        } else {
            self.vrx2_freq_hz = next;
            let _ = self.cmd_tx.send(Command::SetVrx2Frequency(next));
        }
    }

    /// Releases every MIDI PTT, on every transmitter, when learning starts, a mapping is
    /// removed or the MIDI PTT mode changes: the release of a MIDI key held through that
    /// change would otherwise become a learn, find no mapping, or be ignored by the toggle,
    /// and leave the transmitter on. As the control surfaces and the Bluetooth button do.
    pub(super) fn midi_release_ptt(&mut self, why: &str) {
        let held: Vec<bool> = (0u8..3).map(|t| self.tx_latches(t).0.midi).collect();
        log::info!("MIDI: {why}, its PTT released (thetis={} yaesu1={} yaesu2={})", held[0], held[1], held[2]);
        for target in 0u8..3 {
            let (latches, resampled) = self.tx_latches(target);
            *latches = latches.hold(sdr_remote_logic::ptt_intent::PttSource::Midi, false, resampled);
        }
    }

    pub(super) fn render_midi_action_section(ui: &mut egui::Ui, title: &str) {
        ui.add_space(3.0);
        ui.label(RichText::new(title).strong().color(Color32::from_rgb(170, 205, 240)));
    }

    pub(super) fn render_midi_action_single(
        ui: &mut egui::Ui,
        selected: &mut sdr_remote_surface::RadioFunction,
        action: sdr_remote_surface::RadioFunction,
        names: super::yaesu_panel::RadioNames,
    ) {
        ui.selectable_value(selected, action, names.label(action.label()));
    }

    /// The functions to choose from in groups; `screens` false (MIDI) leaves out what only a screen
    /// can do, a receiver's meter.
    pub(super) fn render_midi_action_picker(
        ui: &mut egui::Ui,
        selected: &mut sdr_remote_surface::RadioFunction,
        names: super::yaesu_panel::RadioNames,
        screens: bool,
    ) {
        for (i, (title, functions)) in PICKER.iter().enumerate() {
            if i > 0 {
                super::helpers::rule(ui);
            }
            Self::render_midi_action_section(ui, &names.group_title(title));
            ui.horizontal_wrapped(|ui| {
                for f in functions.iter().filter(|f| screens || f.meter().is_none()) {
                    Self::render_midi_action_single(ui, selected, *f, names);
                }
            });
        }
    }
    pub(super) fn render_midi_screen(&mut self, ui: &mut egui::Ui) {
        self.midi_section_shown = true;
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));

        // Device selection
        ui.horizontal(|ui| {
            ui.label(rust_i18n::t!("screen_midi_device").to_string());
            if ui.button(rust_i18n::t!("screen_refresh").to_string()).clicked() {
                self.midi_ports = crate::midi::MidiManager::list_ports();
            }
        });

        if self.midi_ports.is_empty() && !self.midi.is_connected() {
            ui.label(rust_i18n::t!("screen_no_midi_devices").to_string());
        } else {
            ui.horizontal(|ui| {
                egui::ComboBox::from_id_salt("midi_port")
                    .selected_text(if self.midi_selected_port.is_empty() {
                        rust_i18n::t!("screen_select_device").to_string()
                    } else {
                        self.midi_selected_port.clone()
                    })
                    .show_ui(ui, |ui| {
                        for port in &self.midi_ports {
                            ui.selectable_value(&mut self.midi_selected_port, port.clone(), port);
                        }
                    });

                if self.midi.is_connected() {
                    if ui.button(rust_i18n::t!("screen_disconnect").to_string()).clicked() {
                        self.midi.disconnect();
                    }
                    ui.colored_label(Color32::GREEN, rust_i18n::t!("screen_connected").to_string());
                } else {
                    let can_connect = !self.midi_selected_port.is_empty();
                    if ui.add_enabled(can_connect, egui::Button::new(rust_i18n::t!("screen_connect").to_string())).clicked() {
                        if self.midi.connect(&self.midi_selected_port) {
                            self.save_full_config();
                        }
                    }
                    ui.colored_label(Color32::RED, rust_i18n::t!("screen_disconnected").to_string());
                }
            });
        }

        super::helpers::rule(ui);

        // MIDI PTT mode (independent from main PTT mode)
        let mut mode_changed = false;
        ui.horizontal(|ui| {
            ui.label("MIDI PTT:");
            if ui.selectable_label(!self.midi_ptt_toggle_mode, rust_i18n::t!("screen_push_to_talk").to_string()).clicked() {
                self.midi_ptt_toggle_mode = false;
                self.save_ptt_config();
                mode_changed = true;
            }
            if ui.selectable_label(self.midi_ptt_toggle_mode, rust_i18n::t!("screen_toggle").to_string()).clicked() {
                self.midi_ptt_toggle_mode = true;
                self.save_ptt_config();
                mode_changed = true;
            }
        });
        if mode_changed {
            self.midi_release_ptt("PTT mode changed");
        }

        self.render_encoder_step(ui);

        super::helpers::rule(ui);

        // Activity monitor
        if !self.midi_last_event.is_empty() {
            ui.horizontal(|ui| {
                ui.label(rust_i18n::t!("screen_last_midi").to_string());
                ui.monospace(&self.midi_last_event);
            });
            super::helpers::rule(ui);
        }

        // Mappings table
        ui.label(RichText::new(rust_i18n::t!("screen_mappings").to_string()).strong());

        let mappings = self.midi.get_mappings();
        let mut remove_idx: Option<usize> = None;

        egui::Grid::new("midi_mappings")
            .striped(true)
            .min_col_width(60.0)
            .show(ui, |ui| {
                ui.label(RichText::new(rust_i18n::t!("screen_col_source").to_string()).strong());
                ui.label(RichText::new(rust_i18n::t!("screen_col_type").to_string()).strong());
                ui.label(RichText::new(rust_i18n::t!("screen_col_action").to_string()).strong());
                ui.label("");
                ui.end_row();

                for (i, mapping) in mappings.iter().enumerate() {
                    ui.monospace(mapping.source_label());
                    ui.label(mapping.control_type.label());
                    ui.label(self.radio_named(mapping.action.label()));
                    if ui.small_button("X").clicked() {
                        remove_idx = Some(i);
                    }
                    ui.end_row();
                }
            });

        if let Some(idx) = remove_idx {
            self.midi.remove_mapping(idx);
            self.save_full_config();
            self.midi_release_ptt("mapping removed");
        }

        ui.add_space(8.0);

        // Learn mode / Add mapping
        let mut learn_started = false;
        if let Some(_) = self.midi_learn_for {
            ui.horizontal(|ui| {
                ui.label(rust_i18n::t!("screen_learning").to_string());
                ui.label(RichText::new(self.radio_named(self.midi_learn_action.label())).strong());
                ui.label(rust_i18n::t!("screen_move_control_hint").to_string());
                if ui.button(rust_i18n::t!("screen_cancel").to_string()).clicked() {
                    self.midi_learn_for = None;
                    self.midi.set_learn_mode(false);
                }
            });
        } else {
            ui.horizontal(|ui| {
                ui.label(rust_i18n::t!("screen_add").to_string());
                let names = self.radio_names();
                egui::ComboBox::from_id_salt("midi_learn_action")
                    .selected_text(self.radio_named(self.midi_learn_action.label()))
                    .width(280.0)
                    .show_ui(ui, |ui| {
                        Self::render_midi_action_picker(ui, &mut self.midi_learn_action, names, false);
                    });
                if ui.button(rust_i18n::t!("screen_learn").to_string()).clicked() && self.midi.is_connected() {
                    self.midi_learn_for = Some(mappings.len());
                    self.midi.set_learn_mode(true);
                    learn_started = true;
                }
            });
        }
        if learn_started {
            self.midi_release_ptt("learning started");
        }

        self.render_surface_section(ui);
    }
}

/// The picker in groups, one per radio and channel (RX1, RX2, VRX1, VRX2, Yaesu 1, Yaesu 2),
/// then the SDR as a whole, the tuners and PAs, the Amplitec and the rotor. Every function is in
/// exactly one group (a test holds that), so none falls out of the picker.
pub(super) const PICKER: &[(&str, &[sdr_remote_surface::RadioFunction])] = {
    use sdr_remote_surface::RadioFunction::*;
    &[
        ("RX1", &[
            VfoATune, VfoAVolume, BandUp, BandDown, MasterVolume, ModeCycle, FreqStepUp, FreqStepDown, Rx1ShowFrequency,
            NrToggle, NrLevel, AnfToggle, NbToggle, ApfToggle, AgcMode, AgcGain, FilterWiden, FilterNarrow,
            SqlToggle, SqlLevel, RitToggle, RitOffset, XitToggle, XitOffset, VfoLock, Rx1Mute, RxBalance,
            SpectrumZoom, SpectrumPan, RefLevel, SpectrumRange, WaterfallContrast,
            ModeLsb, ModeUsb, ModeCwL, ModeCwU, ModeFm, ModeAm, ModeDigU, ModeDigL, Rx1Audio, VfoSync,
            Rx1Window, Rx1Level, Rx1Meter,
        ]),
        ("RX2", &[
            VfoBTune, VfoBVolume, Rx2BandUp, Rx2BandDown, Rx2Toggle, VfoSwap,
            Rx2SpectrumZoom, Rx2SpectrumPan, Rx2RefLevel, Rx2SpectrumRange, Rx2WaterfallContrast,
            Rx2FilterWiden, Rx2FilterNarrow, Rx2NrToggle, Rx2NbToggle, Rx2AnfToggle, Rx2ApfToggle, Rx2AgcMode, Rx2AgcGain,
            Rx2SqlToggle, Rx2SqlLevel, Rx2VfoLock, Rx2ShowFrequency, Rx2ModeCycle, Rx2NrLevel,
            Rx2ModeLsb, Rx2ModeUsb, Rx2ModeCwL, Rx2ModeCwU, Rx2ModeFm, Rx2ModeAm, Rx2ModeDigU, Rx2ModeDigL, Rx2Window, Rx2Level, Rx2Meter,
        ]),
        ("VRX1", &[Vrx1Tune, Vrx1Volume, Vrx1Audio, Vrx1ShowFrequency, Vrx1ModeCycle, Vrx1ModeLsb, Vrx1ModeUsb, Vrx1ModeAm, Vrx1ModeFm, Vrx1CopyVfo, Vrx1FilterWiden, Vrx1FilterNarrow,
            Vrx1SpectrumZoom, Vrx1RefLevel, Vrx1SpectrumRange, Vrx1Window, Vrx1Level, Vrx1Meter]),
        ("VRX2", &[Vrx2Tune, Vrx2Volume, Vrx2Audio, Vrx2ShowFrequency, Vrx2ModeCycle, Vrx2ModeLsb, Vrx2ModeUsb, Vrx2ModeAm, Vrx2ModeFm, Vrx2CopyVfo, Vrx2FilterWiden, Vrx2FilterNarrow,
            Vrx2SpectrumZoom, Vrx2RefLevel, Vrx2SpectrumRange, Vrx2Window, Vrx2Level, Vrx2Meter]),
        ("Yaesu 1", &[
            YaesuPtt, Radio1Tune, YaesuVolume, Radio1BandUp, Radio1BandDown, YaesuRfGain, YaesuMicGain,
            YaesuSquelch, YaesuRfPower, Radio1ModeCycle, Radio1AtuTune, Radio1Atu, Radio1AEqualsB,
            Radio1Split, Radio1VfoAB, Radio1ModeLsb, Radio1ModeUsb, Radio1ModeCwL, Radio1ModeCwU, Radio1ModeFm, Radio1ModeAm, Radio1ModeDigU, Radio1ModeDigL,
            Radio1Audio, Radio1Att, Radio1BkIn, Radio1Nar, Radio1Dnf, Radio1Agc, Radio1Ipo, Radio1Rit, Radio1Xit, Radio1ClarClear, Radio1MemUp, Radio1MemDown, Radio1Scan, Radio1VfoMem, Radio1Window, Radio1Level, Radio1Meter,
        ]),
        ("Yaesu 2", &[
            Radio2Ptt, Radio2Tune, Radio2Volume, Radio2BandUp, Radio2BandDown, Radio2RfGain,
            Radio2Squelch, Radio2RfPower, Radio2MicGain, Radio2ModeCycle, Radio2AtuTune, Radio2Atu,
            Radio2AEqualsB, Radio2Split, Radio2VfoAB, Radio2ModeLsb, Radio2ModeUsb, Radio2ModeCwL, Radio2ModeCwU, Radio2ModeFm, Radio2ModeAm, Radio2ModeDigU, Radio2ModeDigL,
            Radio2Audio, Radio2Att, Radio2BkIn, Radio2Nar, Radio2Dnf, Radio2Agc, Radio2Ipo, Radio2Rit, Radio2Xit, Radio2ClarClear, Radio2MemUp, Radio2MemDown, Radio2Scan, Radio2VfoMem, Radio2Window, Radio2Level, Radio2Meter,
        ]),
        ("SDR", &[Ptt, TxGain, Drive, TuneToggle, TuneDrive, MicAgcToggle, PowerToggle, MonVolume, CwSpeed, MuteAll]),
        ("Audio", &[MicLevel, Record, PlayRecording]),
        ("Tuner", &[TunerTune, TunerAbort, TunerSelect, TunerYellow, TunerThreshold, TunerTunedBelow, TunerHysteresis, TunerMinPress, TunerMinTune]),
        ("SPE", &[SpeTune, SpePowerToggle, SpeOperate, SpeDriveUp, SpeDriveDown]),
        ("RF2K-S", &[
            Rf2kTune, Rf2kOperate, Rf2kDriveUp, Rf2kDriveDown, Rf2kShowFrequency, Rf2kSwr, Rf2kTemperature, Rf2kCurrent, Rf2kPower,
            Rf2kAnt1, Rf2kAnt2, Rf2kAnt3, Rf2kAnt4, Rf2kAntExt, Rf2kAntToggle, Rf2kTunerBypass, Rf2kTunerReset, Rf2kTunerStore,
            Rf2kErrorReset,
        ]),
        ("Amplitec", &[
            AmplitecA1, AmplitecA2, AmplitecA3, AmplitecA4, AmplitecA5, AmplitecA6, AmplitecAStep,
            AmplitecB1, AmplitecB2, AmplitecB3, AmplitecB4, AmplitecB5, AmplitecB6, AmplitecBStep,
        ]),
        ("Rotor", &[RotorTarget, RotorGo, RotorStop]),
        ("Ultrabeam", &[
            UltrabeamSync, Ultrabeam180, UltrabeamStep, UltrabeamBand, UltrabeamGo, UltrabeamBand40m, UltrabeamBand30m, UltrabeamBand20m,
            UltrabeamBand17m, UltrabeamBand15m, UltrabeamBand12m, UltrabeamBand10m, UltrabeamBand6m, UltrabeamElements,
        ]),
    ]
};


impl SdrRemoteApp {
    /// The tuning step of a click of a knob, on MIDI and on the panels alike (`run_relative` reads
    /// it for both): one setting, shown on the MIDI tab and in the settings of the panel window.
    pub(super) fn render_encoder_step(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label(rust_i18n::t!("screen_encoder_step").to_string()).on_hover_text(rust_i18n::t!("screen_encoder_step_hover").to_string());
            for step in sdr_remote_logic::radio_function::ENCODER_STEPS {
                let label = sdr_remote_logic::radio_function::encoder_step_label(step);
                let btn = if self.midi_encoder_hz == step {
                    egui::Button::new(RichText::new(label).size(11.0).strong())
                        .fill(Color32::from_rgb(100, 160, 230))
                } else {
                    egui::Button::new(RichText::new(label).size(11.0))
                };
                if ui.add(btn).on_hover_text(rust_i18n::t!("screen_encoder_step_hover").to_string()).clicked() {
                    self.midi_encoder_hz = step;
                    self.save_full_config();
                }
            }
        });
    }
}

#[cfg(test)]
mod picker_tests {
    use super::PICKER;
    use sdr_remote_surface::RadioFunction;

    /// Every function in exactly one group: a new function that is not placed fails here, and
    /// one placed twice too.
    #[test]
    fn every_function_is_in_one_group() {
        for f in RadioFunction::ALL {
            let groups: Vec<&str> = PICKER.iter().filter(|(_, fs)| fs.contains(f)).map(|(t, _)| *t).collect();
            assert_eq!(groups.len(), 1, "{f:?} in {groups:?}");
            let in_group = PICKER.iter().flat_map(|(_, fs)| fs.iter()).filter(|x| *x == f).count();
            assert_eq!(in_group, 1, "{f:?} twice in a group");
        }
    }

    /// A function is in the group its name says: a name that begins with a group's word is in
    /// that group, and a group with such a word holds only names that begin with it (the A/B
    /// swap of RX2 aside). So a function cannot sit in the wrong radio's group unseen.
    #[test]
    fn each_function_is_in_the_group_its_name_says() {
        let words = [
            ("RX1", "RX1 "),
            ("RX2", "RX2 "),
            ("VRX1", "VRX1 "),
            ("VRX2", "VRX2 "),
            ("Yaesu 1", "Radio1 "),
            ("Yaesu 2", "Radio2 "),
            ("SDR", "SDR "),
            ("Amplitec", "Amplitec "),
            ("Rotor", "Rotor "),
            ("Ultrabeam", "Ultrabeam "),
            ("Tuner", "Tuner "),
            ("SPE", "SPE "),
            ("RF2K-S", "RF2K"),
        ];
        let group_of = |f: &RadioFunction| PICKER.iter().find(|(_, fs)| fs.contains(f)).map(|(t, _)| *t);
        for f in RadioFunction::ALL {
            for (group, word) in words {
                if f.label().starts_with(word) {
                    assert_eq!(group_of(f), Some(group), "{f:?}");
                }
            }
        }
        for (group, word) in words.iter().filter(|(g, _)| !matches!(*g, "RX1" | "SDR")) {
            let (_, fs) = PICKER.iter().find(|(t, _)| t == group).unwrap();
            for f in fs.iter().filter(|f| **f != RadioFunction::VfoSwap) {
                assert!(f.label().starts_with(word), "{f:?} in {group}");
            }
        }
    }

    /// The tuning step of a knob is one setting with one row: on the MIDI tab, and in the panel
    /// window's settings; and a panel's knob turns through the same
    /// `run_relative` that reads it.
    #[test]
    fn the_knob_step_is_one_row_on_the_tab_and_one_in_the_window() {
        let code = |src: &str| sdr_remote_core::source_text::production_code(src);
        let midi = code(include_str!("midi_screen.rs"));
        let surface = code(include_str!("surface_screen.rs"));
        assert_eq!(midi.matches("self.render_encoder_step(ui);").count(), 1);
        assert_eq!(surface.matches("self.render_encoder_step(ui);").count(), 1);
        let settings = &surface[surface.find("fn render_surface_settings(").expect("the settings")..];
        assert!(settings[..settings.find("\n    }\n").unwrap()].contains("self.render_encoder_step(ui);"), "in the settings of the panel window");
        assert_eq!(midi.matches("self.midi_encoder_hz = step;").count(), 1, "one place sets it");
        assert_eq!(midi.matches("self.midi_encoder_hz = step;\n                    self.save_full_config();").count(), 1, "and saves it");
        let step = code(include_str!("../../../sdr-remote-logic/src/panel_step.rs"));
        assert!(step.contains("if run_relative(h, f, steps) {"));
    }

    /// The groups the owner asked for (2026-12-08), each a radio or a channel of its own.
    #[test]
    fn each_radio_and_channel_has_its_own_group() {
        let titles: Vec<&str> = PICKER.iter().map(|(t, _)| *t).collect();
        assert_eq!(&titles[..6], ["RX1", "RX2", "VRX1", "VRX2", "Yaesu 1", "Yaesu 2"]);
    }
}
