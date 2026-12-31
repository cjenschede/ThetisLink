// SPDX-License-Identifier: GPL-2.0-or-later
//! The desktop app as the front-end the radio functions run on (`sdr_remote_logic::radio_function`):
//! its fields, its commands and what only it does. MIDI and the control surfaces call the
//! functions through `run_press`, `run_absolute` and `run_relative` here.

use super::*;
use sdr_remote_logic::radio_function::{self as functions, RadioHost};
use sdr_remote_surface::RadioFunction;

pub(super) use sdr_remote_logic::radio_function::{fraction_of_128, rx_balance_wire};

impl SdrRemoteApp {
    /// A button: `pressed` true on the way down, false on the way up.
    pub(super) fn run_press(&mut self, action: RadioFunction, pressed: bool) {
        functions::run_press(self, action, pressed);
    }

    /// A position, `frac` 0..1 from bottom to top.
    pub(super) fn run_absolute(&mut self, action: RadioFunction, frac: f32) {
        functions::run_absolute(self, action, frac);
    }

    /// A number of steps, positive clockwise. Returns whether the function has a step of its
    /// own; a position function without one is moved by the caller through `position`.
    pub(super) fn run_relative(&mut self, action: RadioFunction, delta: i8) -> bool {
        functions::run_relative(self, action, delta)
    }

    /// The log curve of the volume sliders (0.001..=1.0, logarithmic), for a position 0..1.
    pub(super) fn midi_log_volume(frac: f32) -> f32 {
        functions::midi_log_volume(frac)
    }
}

macro_rules! desktop_fields {
    ($(($get:ident, $set:ident): $t:ty),* $(,)?) => {
        $(
            fn $set(&mut self, value: $t) {
                self.$get = value;
            }
        )*
    };
}

impl RadioHost for SdrRemoteApp {
    sdr_remote_logic::with_radio_host_fields!(desktop_fields);

    fn set_surface_amplitec_in_use(&mut self, value: [Option<(u8, u8)>; 2]) {
        self.surface_amplitec_in_use = value;
    }
    fn set_surface_tuner_turned_at(&mut self, value: Option<std::time::Instant>) {
        self.surface_tuner_turned_at = value;
    }
    fn set_surface_ub_element(&mut self, value: u8) {
        self.surface_ub_element = value;
    }
    fn set_tuner_edit(&mut self, value: Option<super::radio_state::TunerEdit>) {
        self.tuner_edit = value;
    }
    fn set_tuner_choice(&mut self, value: Option<(u8, String)>) {
        self.tuner_choice = value;
    }
    fn send(&mut self, command: Command) {
        let _ = self.cmd_tx.send(command);
    }
    fn midi_ptt(&mut self, target: u8, pressed: bool) {
        match target {
            0 => {
                // Thetis, the same way as YaesuPtt below (build 77).
                if self.midi_ptt_toggle_mode {
                    if pressed {
                        self.thetis_latches = self.thetis_latches.latching_press(
                            sdr_remote_logic::ptt_intent::PttSource::Midi,
                            self.thetis_resampled_sources(),
                        );
                    }
                } else {
                    self.thetis_latches.midi = pressed;
                }
            }
            1 => {
                if self.midi_ptt_toggle_mode {
                    if pressed {
                        self.yaesu_latches[0] = self.yaesu_latches[0]
                            .latching_press(
                                sdr_remote_logic::ptt_intent::PttSource::Midi,
                                self.resampled_sources(0),
                            );
                    }
                } else {
                    self.yaesu_latches[0].midi = pressed;
                }
            }
            _ => {
                if self.midi_ptt_toggle_mode {
                    if pressed {
                        self.yaesu_latches[1] = self.yaesu_latches[1]
                            .latching_press(
                                sdr_remote_logic::ptt_intent::PttSource::Midi,
                                self.resampled_sources(1),
                            );
                    }
                } else {
                    self.yaesu_latches[1].midi = pressed;
                }
            }
        }
    }
    fn freq_steps(&self) -> &'static [u64] {
        crate::ui::controls::frequency::FREQ_STEPS
    }
    fn band_memory(&self, band: &str) -> Option<sdr_remote_logic::band_memory::BandMemory> {
        self.band_mem.get(band).copied()
    }
    fn keep_band_memory(&mut self, band: &str, memory: sdr_remote_logic::band_memory::BandMemory) {
        self.band_mem.insert(band.to_string(), memory);
    }
    /// The settings file, once per band switch.
    fn band_switched(&mut self) {
        self.save_full_config();
    }
    fn toggle_rx1_audio(&mut self) {
        SdrRemoteApp::toggle_rx1_audio(self)
    }
    fn toggle_rx2_audio(&mut self) {
        SdrRemoteApp::toggle_rx2_audio(self)
    }
    fn toggle_vrx_audio(&mut self, vrx: u8) {
        SdrRemoteApp::toggle_vrx_audio(self, VrxChannel::of(vrx))
    }
    fn vrx_step_mode(&mut self, vrx: u8, delta: i32) {
        if self.vrx_usable(VrxChannel::of(vrx)) {
            self.vrx_step_mode(VrxChannel::of(vrx), delta);
        }
    }
    fn vrx_select_mode(&mut self, vrx: u8, mode: u8) {
        let ch = VrxChannel::of(vrx);
        if let Some(mode) = super::helpers::vrx_mode_number(mode).filter(|_| self.vrx_usable(ch)) {
            self.vrx_set_mode(ch, mode);
        }
    }
    fn toggle_yaesu_audio(&mut self, slot: u8) {
        SdrRemoteApp::toggle_yaesu_audio(self, slot)
    }
    fn toggle_thetis_tune(&mut self) {
        SdrRemoteApp::toggle_thetis_tune(self)
    }
    fn thetis_mode_locked(&self) -> bool {
        SdrRemoteApp::thetis_mode_locked(self)
    }
    fn ub_track_vfo(&self) -> (u64, &'static str) {
        SdrRemoteApp::ub_track_vfo(self)
    }
    fn vrx_copy_vfo(&mut self, vrx: u8) {
        SdrRemoteApp::vrx_copy_vfo(self, VrxChannel::of(vrx))
    }
    fn vrx_step_filter(&mut self, vrx: u8, dir: sdr_remote_logic::filter_width::Step) {
        SdrRemoteApp::vrx_step_filter(self, VrxChannel::of(vrx), dir)
    }
    fn vrx_view(&self, vrx: u8) -> sdr_remote_logic::radio_function::VrxView {
        SdrRemoteApp::vrx_view(self, VrxChannel::of(vrx))
    }
    fn vrx_set_zoom(&mut self, vrx: u8, zoom: f32) {
        SdrRemoteApp::vrx_set_zoom(self, VrxChannel::of(vrx), zoom)
    }
    fn vrx_set_ref(&mut self, vrx: u8, ref_db: f32) {
        SdrRemoteApp::vrx_set_ref(self, VrxChannel::of(vrx), ref_db)
    }
    fn vrx_set_range(&mut self, vrx: u8, range_db: f32) {
        SdrRemoteApp::vrx_set_range(self, VrxChannel::of(vrx), range_db)
    }
    fn rf2k_antenna_pair(&self) -> (u8, u8) {
        self.surface_config.rf2k_antennas
    }
    fn toggle_window(&mut self, f: RadioFunction) {
        SdrRemoteApp::toggle_window(self, f)
    }
    fn toggle_recording(&mut self) {
        SdrRemoteApp::toggle_recording(self)
    }
    fn toggle_playback(&mut self) {
        SdrRemoteApp::toggle_playback(self)
    }
    fn yaesu_switch(&mut self, slot: u8, bit: u8) {
        SdrRemoteApp::yaesu_switch(self, slot, bit)
    }
    fn select_sdr_mode(&mut self, rx2: bool, mode: u8) {
        if self.cmd_tx.send(if rx2 { Command::SetModeRx2(mode) } else { Command::SetMode(mode) }).is_ok() {
            self.mode_taken_here(rx2, mode);
        }
    }
    fn select_sdr_agc(&mut self, rx2: bool, agc: u8) {
        let id = if rx2 { ControlId::Rx2AgcMode } else { ControlId::AgcMode };
        if self.cmd_tx.send(Command::SetControl(id, agc as u16)).is_ok() {
            if rx2 { self.rx2_agc_mode = agc } else { self.agc_mode = agc }
            self.tci_control_changed_at = Some(std::time::Instant::now());
        }
    }
    fn select_yaesu_mode(&mut self, slot: u8, mode: u8) {
        if self.cmd_tx.send(if slot == 1 { Command::SetYaesu2Mode(mode) } else { Command::SetYaesuMode(mode) }).is_ok() {
            if slot == 1 { self.yaesu2_mode = mode } else { self.yaesu_mode = mode }
            self.yaesu_held_here(slot);
        }
    }
    fn select_yaesu_level(&mut self, slot: u8, index: u8, value: u8) {
        if self.cmd_tx.send(Command::SetYaesuControl(slot, index, value as u16)).is_ok() {
            if slot == 1 {
                self.yaesu2_feature_levels[index as usize] = value;
            } else {
                self.yaesu_feature_levels[index as usize] = value;
            }
            self.yaesu_held_here(slot);
        }
    }
    fn zoom_range(&self, allow_zoom_below_2x: bool) -> std::ops::RangeInclusive<f32> {
        super::spectrum::zoom_range(allow_zoom_below_2x)
    }
    fn pan_limit(&self, zoom: f32) -> f32 {
        super::spectrum::pan_limit(zoom)
    }
    fn ref_db_range(&self) -> std::ops::RangeInclusive<f32> {
        super::spectrum::REF_DB_RANGE
    }
    fn range_db_range(&self) -> std::ops::RangeInclusive<f32> {
        super::spectrum::RANGE_DB_RANGE
    }
    fn wf_contrast_range(&self) -> std::ops::RangeInclusive<f32> {
        super::spectrum::WF_CONTRAST_RANGE
    }
    fn midi_set_zoom(&mut self, rx2: bool, zoom: f32) {
        SdrRemoteApp::midi_set_zoom(self, rx2, zoom)
    }
    fn midi_set_pan(&mut self, rx2: bool, pan: f32) {
        SdrRemoteApp::midi_set_pan(self, rx2, pan)
    }
    fn midi_set_ref(&mut self, rx2: bool, ref_db: f32) {
        SdrRemoteApp::midi_set_ref(self, rx2, ref_db)
    }
    fn midi_set_range(&mut self, rx2: bool, range_db: f32) {
        SdrRemoteApp::midi_set_range(self, rx2, range_db)
    }
    fn midi_set_contrast(&mut self, rx2: bool, contrast: f32) {
        SdrRemoteApp::midi_set_contrast(self, rx2, contrast)
    }
    fn midi_vrx_tune(&mut self, vrx: u8, delta: i8, step_hz: u64) {
        SdrRemoteApp::midi_vrx_tune(self, vrx, delta, step_hz)
    }
    fn set_pending_freq_a(&mut self, freq: u64) {
        SdrRemoteApp::set_pending_freq_a(self, freq)
    }
    fn set_pending_freq_b(&mut self, freq: u64) {
        SdrRemoteApp::set_pending_freq_b(self, freq)
    }
    fn set_pending_yaesu_freq(&mut self, slot: u8, freq: u64) {
        SdrRemoteApp::set_pending_yaesu_freq(self, slot, freq)
    }
}

#[cfg(test)]
mod tests {
    /// A Yaesu key works on the slot its name says, and a switch key on the bit of its button;
    /// AGC and the pre-amp go round as their buttons.
    #[test]
    fn a_yaesu_key_is_its_buttons() {
        use crate::ui::radio_state::yaesu_switch_bit;
        use sdr_remote_surface::RadioFunction;
        use sdr_remote_surface::RadioFunction::*;
        for f in RadioFunction::ALL.iter().filter(|f| f.label().starts_with("Radio1 ") || f.label().starts_with("Radio2 ")) {
            assert_eq!(sdr_remote_logic::radio_function::yaesu_slot(*f), if f.label().starts_with("Radio2 ") { 1 } else { 0 }, "{f:?}");
        }
        for (f, bit) in [(Radio1Att, 0), (Radio2BkIn, 1), (Radio1Nar, 2), (Radio2Dnf, 3), (Radio1Rit, 21), (Radio2Xit, 22)] {
            assert_eq!(yaesu_switch_bit(f), Some(bit), "{f:?}");
        }
        assert_eq!(yaesu_switch_bit(Radio1Agc), None);
        use sdr_remote_logic::radio_function::{step_in, YAESU_AGC_CYCLE, YAESU_IPO_CYCLE};
        assert_eq!([1, 2, 3, 4, 0].map(|a| step_in(&YAESU_AGC_CYCLE, a, 1)), [2, 3, 4, 1, 1], "FAST MID SLOW AUTO, never OFF");
        assert_eq!([0, 1, 2].map(|i| step_in(&YAESU_IPO_CYCLE, i, 1)), [1, 2, 0]);
    }
}
